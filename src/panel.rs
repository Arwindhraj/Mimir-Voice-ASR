use ksni::{MenuItem, blocking::TrayMethods, menu::StandardItem};
use std::sync::mpsc::Sender;

pub enum Action {
    Pause,
    Resume,
    Quit,
    Settings,
    History,
    Toggle,
    Cancel,
    Ui(serde_json::Value),
    Closed,
}

pub struct Panel {
    pub label: String,
    paused: bool,
    commands: Sender<Action>,
}

impl Panel {
    pub fn start(commands: Sender<Action>) -> Result<ksni::blocking::Handle<Self>, ksni::Error> {
        Self {
            label: String::new(),
            paused: false,
            commands,
        }
        .spawn()
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }
}

impl ksni::Tray for Panel {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "mimir-voice".into()
    }

    fn title(&self) -> String {
        if self.paused {
            "Mimir Voice — Paused"
        } else {
            "Mimir Voice"
        }
        .into()
    }

    fn icon_name(&self) -> String {
        "mimir-voice".into()
    }

    fn x_ayatana_label(&self) -> String {
        if self.paused {
            "Paused".into()
        } else {
            self.label.clone()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: if self.paused {
                    "Resume dictation"
                } else {
                    "Pause dictation"
                }
                .into(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.commands.send(if this.paused {
                        Action::Resume
                    } else {
                        Action::Pause
                    });
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: if self.label.starts_with("Listening") {
                    "Finish dictation"
                } else {
                    "Start dictation"
                }
                .into(),
                enabled: !self.paused
                    && (self.label.is_empty() || self.label.starts_with("Listening")),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.commands.send(Action::Toggle);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Cancel recording".into(),
                enabled: self.label.starts_with("Listening"),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.commands.send(Action::Cancel);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Settings…".into(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.commands.send(Action::Settings);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Recent dictations".into(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.commands.send(Action::History);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit Mimir Voice".into(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.commands.send(Action::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}
