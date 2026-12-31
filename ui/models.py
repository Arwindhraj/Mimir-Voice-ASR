def word_error(reference, text):
    # Levenshtein distance in words, ignoring punctuation and case.
    words = lambda s: re.findall(r"\w+", s.casefold())
    ref, hyp = words(reference), words(text)
    if not ref:
        return "No reference"
    row = list(range(len(hyp) + 1))
    for i, word in enumerate(ref, 1):
        new = [i]
        for j, actual in enumerate(hyp, 1):
            new.append(min(row[j] + 1, new[-1] + 1, row[j - 1] + (actual != word)))
        row = new
    return f"{100 * row[-1] / len(ref):.1f}% word error"


def languages(pack):
    output = subprocess.check_output([exe, "--pack", pack, "--languages"], timeout=20)
    return json.loads(output)


class Comparison:
    def __init__(self, w, page, source, language):
        self.w, self.source, self.language = w, source, language
        self.rec = None
        self.tmp = tempfile.TemporaryDirectory(prefix="mimir-", dir=os.environ["XDG_RUNTIME_DIR"])
        self.wav = Path(self.tmp.name) / "sample.wav"
        section = group(
            page,
            "Compare installed models",
            "Record up to 30 seconds. Each compatible pack hears the same sample. Closing Settings deletes it.",
        )
        row = Adw.ActionRow(
            title="Speech sample", subtitle="Uses the microphone selected under Dictation"
        )
        self.record = button("Record", self.capture)
        row.add_suffix(self.record)
        section.add(row)
        self.ref = field(section, "Words you actually spoke", "")
        self.run = button("Compare models", self.compare, "suggested-action")
        self.run.set_sensitive(False)
        section.add(self.run)
        self.output = group(
            page, "Results", "Lower word error is better. Timing excludes loading the model."
        )
        self.rows = []
        self.closed = False
        w.connect("close-request", self.close)

    def close(self, *_):
        self.closed = True
        if self.rec:
            GLib.source_remove(self.timer)
            self.stop()
        self.tmp.cleanup()
        return False

    def stop(self):
        self.rec.terminate()
        self.rec.wait()
        self.out.close()
        self.rec = None
        self.record.set_label("Record again")
        self.w.save.set_sensitive(True)

    def capture(self):
        if self.rec:
            GLib.source_remove(self.timer)
            self.stop()
            audio = (self.wav.parent / "audio").read_bytes()[:960000]
            if len(audio) < 6400:
                self.w.toast("No audio captured. Check the selected input.")
                return
            with wave.open(str(self.wav), "wb") as f:
                f.setparams((1, 2, 16000, 0, "NONE", "NONE"))
                f.writeframes(audio)
            self.run.set_sensitive(True)
        else:
            args = [
                "parec",
                "--raw",
                "--rate=16000",
                "--channels=1",
                "--format=s16le",
                "--latency-msec=20",
            ]
            if self.source.value():
                args += ["--device", self.source.value()]
            self.out = open(self.wav.parent / "audio", "wb")
            self.rec = subprocess.Popen(args, stdout=self.out, stdin=subprocess.DEVNULL)
            self.record.set_label("Stop recording")
            self.w.save.set_sensitive(False)
            self.run.set_sensitive(False)
            self.timer = GLib.timeout_add(30000, self.capture)

    def compare(self):
        lang, ref = self.language.value(), self.ref.get_text()
        for row in self.rows:
            self.output.remove(row)
        self.rows = []
        self.run.set_label("Transcribing…")
        self.run.set_sensitive(False)
        self.record.set_sensitive(False)

        def work():
            results = []
            paths = list(models.glob("*.tzf"))
            if (models / "miskal-en.fry").exists() and (models / "spm-en-1024-v1.model").exists():
                paths.append(models / "miskal-en.fry")
            for path in sorted(paths):
                try:
                    if lang not in languages(path.stem):
                        continue
                    data = json.loads(
                        subprocess.check_output(
                            [
                                exe,
                                "--benchmark",
                                "--wav",
                                str(self.wav),
                                "--pack",
                                path.stem,
                                "--language",
                                lang,
                            ],
                            timeout=120,
                        )
                    )
                    score = word_error(ref, data["text"])
                    speed = data["duration"] / max(data["seconds"], 0.00001)
                    results.append(
                        (
                            path.stem,
                            f"{data['seconds']:.3f} s · {speed:.1f}× realtime · {score}\n{data['text']}",
                        )
                    )
                except Exception as e:
                    results.append((path.stem, str(e)))
            GLib.idle_add(self.complete, results)

        threading.Thread(target=work, daemon=True).start()

    def complete(self, results):
        if self.closed:
            return
        self.record.set_sensitive(True)
        self.run.set_sensitive(True)
        self.run.set_label("Compare models")
        for name, summary in results:
            row = Adw.ActionRow(title=name, subtitle=summary, use_markup=False)
            self.output.add(row)
            self.rows.append(row)
        if len(results) < 2:
            self.w.toast("Install another pack for this language to compare.")
