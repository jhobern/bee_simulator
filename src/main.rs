use std::io;
use std::time::{Duration, Instant};

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event};

use bee_simulator::app::App;
use bee_simulator::ui;

fn main() -> io::Result<()> {
    let mut terminal = ratatui::init();
    let mut app = App::new();
    let result = run(&mut terminal, &mut app);
    ratatui::restore();
    result
}

fn run(terminal: &mut DefaultTerminal, app: &mut App) -> io::Result<()> {
    let mut last = Instant::now();
    let mut acc = Duration::ZERO;

    while app.running {
        terminal.draw(|frame| ui::render(frame, app))?;

        // Input (non-blocking-ish poll keeps the frame rate responsive).
        if event::poll(Duration::from_millis(16))?
            && let Event::Key(key) = event::read()?
        {
            app.on_key(key)
        }

        // Advance the simulation based on wall-clock time and current speed.
        let now = Instant::now();
        acc += now.saturating_duration_since(last);
        last = now;

        if let Some(per_tick) = app.speed.tick_interval() {
            let mut steps = 0;
            while acc >= per_tick && steps < 8 {
                app.tick();
                acc -= per_tick;
                steps += 1;
            }
            // Autosave once when a new season rolls over (kept out of tick()).
            if app.should_autosave() {
                app.autosave();
            }
            // If we've fallen far behind (e.g. after a pause), don't spiral.
            if steps == 8 {
                acc = Duration::ZERO;
            }
        } else {
            acc = Duration::ZERO;
        }
    }

    Ok(())
}
