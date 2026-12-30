//! A click-through X11 status window. Its background pixmap survives expose events.
use anyhow::{Result, ensure};
use cairo::{Context, FontSlant, FontWeight, Format, ImageSurface};
use std::time::{Duration, Instant};
use x11rb::{
    connection::Connection,
    protocol::{
        randr::ConnectionExt as _,
        shape::{ConnectionExt as _, SK, SO},
        xproto::*,
    },
    rust_connection::RustConnection,
};

const HEIGHT: u16 = 44;
const WIDTH: u16 = 320;

pub struct Indicator {
    window: Window,
    pixmap: Pixmap,
    gc: Gcontext,
    expires: Option<Instant>,
}

#[derive(Clone, Copy)]
pub enum Status {
    Listening,
    Working,
    Done,
    Warning,
}

impl Indicator {
    pub fn new(c: &RustConnection, root: Window) -> Result<Self> {
        let window = c.generate_id()?;
        let pixmap = c.generate_id()?;
        let gc = c.generate_id()?;
        ensure!(
            c.get_geometry(root)?.reply()?.depth == 24,
            "indicator requires a 24-bit X11 root window"
        );
        c.create_pixmap(24, pixmap, root, WIDTH, HEIGHT)?.check()?;
        c.create_gc(gc, pixmap, &CreateGCAux::new())?.check()?;
        c.create_window(
            24,
            window,
            root,
            0,
            0,
            WIDTH,
            HEIGHT,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new()
                .override_redirect(1)
                .background_pixmap(pixmap),
        )?
        .check()?;
        c.shape_rectangles(
            SO::SET,
            SK::INPUT,
            ClipOrdering::UNSORTED,
            window,
            0,
            0,
            &[],
        )?
        .check()?;
        Ok(Self {
            window,
            pixmap,
            gc,
            expires: None,
        })
    }

    pub fn show(
        &mut self,
        c: &RustConnection,
        root: Window,
        status: Status,
        label: &str,
        level: f64,
    ) -> Result<()> {
        let (color, timeout) = match status {
            Status::Listening => ((1., 0.35, 0.37), None),
            Status::Working => ((0.52, 0.74, 1.), None),
            Status::Done => ((0.35, 0.86, 0.67), Some(1000)),
            Status::Warning => ((1., 0.73, 0.31), Some(2800)),
        };
        self.expires = timeout.map(|ms| Instant::now() + Duration::from_millis(ms));
        let mut surface = ImageSurface::create(Format::Rgb24, WIDTH.into(), HEIGHT.into())?;
        let ctx = Context::new(&surface)?;
        ctx.set_source_rgb(0.105, 0.118, 0.15);
        ctx.paint()?;
        ctx.set_source_rgb(color.0, color.1, color.2);
        ctx.arc(23., 22., 5., 0., std::f64::consts::TAU);
        ctx.fill()?;
        ctx.select_font_face("Sans", FontSlant::Normal, FontWeight::Bold);
        ctx.set_font_size(14.);
        ctx.set_source_rgb(0.96, 0.97, 1.);
        ctx.move_to(39., 27.);
        let mut width = (ctx.text_extents(label)?.x_advance().ceil() as u16 + 60).min(WIDTH);
        ctx.show_text(label)?;
        if matches!(status, Status::Listening) {
            for n in 0..8 {
                if level * 8.0 > n as f64 {
                    ctx.set_source_rgb(0.37, 0.91, 0.74)
                } else {
                    ctx.set_source_rgb(0.29, 0.31, 0.36)
                }
                ctx.rectangle(width as f64 - 6. + n as f64 * 5., 15., 3., 14.);
                ctx.fill()?;
            }
            width = (width + 48).min(WIDTH);
        }
        drop(ctx);
        c.put_image(
            ImageFormat::Z_PIXMAP,
            self.pixmap,
            self.gc,
            WIDTH,
            HEIGHT,
            0,
            0,
            0,
            24,
            &surface.data()?,
        )?;

        let (x, y) = position(c, root, width)?;
        c.configure_window(
            self.window,
            &ConfigureWindowAux::new()
                .x(x)
                .y(y)
                .width(u32::from(width))
                .stack_mode(StackMode::ABOVE),
        )?;
        let rows: Vec<_> = (0..HEIGHT)
            .map(|y| {
                let radius = f64::from(HEIGHT) / 2.;
                let dy = f64::from(y) + 0.5 - radius;
                let x = (radius - (radius * radius - dy * dy).sqrt()).round() as u16;
                Rectangle {
                    x: x as i16,
                    y: y as i16,
                    width: width - 2 * x,
                    height: 1,
                }
            })
            .collect();
        c.shape_rectangles(
            SO::SET,
            SK::BOUNDING,
            ClipOrdering::UNSORTED,
            self.window,
            0,
            0,
            &rows,
        )?;
        c.clear_area(false, self.window, 0, 0, 0, 0)?;
        c.map_window(self.window)?;
        c.flush()?;
        Ok(())
    }

    pub fn tick(&mut self, c: &RustConnection) -> Result<()> {
        if self
            .expires
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            c.unmap_window(self.window)?;
            c.flush()?;
            self.expires = None;
        }
        Ok(())
    }
}

fn position(c: &RustConnection, root: Window, width: u16) -> Result<(i32, i32)> {
    let mouse = c.query_pointer(root)?.reply()?;
    let (px, py) = (i32::from(mouse.root_x), i32::from(mouse.root_y));
    if let Ok(reply) = c.randr_get_monitors(root, true)?.reply() {
        for m in reply.monitors {
            let (x, y) = (i32::from(m.x), i32::from(m.y));
            let (w, h) = (i32::from(m.width), i32::from(m.height));
            if (x..x + w).contains(&px) && (y..y + h).contains(&py) {
                return Ok((x + (w - i32::from(width)) / 2, y + h - 108));
            }
        }
    }
    let screen = c.get_geometry(root)?.reply()?;
    Ok((
        (i32::from(screen.width) - i32::from(width)) / 2,
        i32::from(screen.height) - 108,
    ))
}
