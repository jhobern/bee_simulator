//! Renders the operation dashboard to text so the prototype can be eyeballed.
use bee_simulator::app::{App, ViewMode};
use bee_simulator::sim::TICKS_PER_DAY;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn dump(term: &Terminal<TestBackend>, label: &str) {
    let buf = term.backend().buffer();
    println!("\n=== {label} ===");
    for y in 0..buf.area.height {
        let mut row = String::new();
        for x in 0..buf.area.width {
            row.push_str(buf[(x, y)].symbol());
        }
        println!("{}", row.trim_end());
    }
}

fn main() {
    let mut app = App::with_seed(100);
    app.view = ViewMode::Operation;

    // Build an operation: a few yards scattered around, several hives each.
    let base = app.apiaries[0].pos;
    for (n, off) in [(40, 20), (-90, 55), (130, -30)].iter().enumerate() {
        let mut ap = app.apiaries[0].clone();
        ap.pos = (base.0 + off.0, base.1 + off.1);
        for _ in 0..n {
            let h = ap.hives[0].clone();
            ap.hives.push(h);
        }
        app.apiaries.push(ap);
    }

    let mut term = Terminal::new(TestBackend::new(108, 14)).unwrap();
    term.draw(|f| bee_simulator::ui::render(f, &app)).unwrap();
    dump(&term, "Day 0 - nothing has ever been opened");

    // A round of inspections, then let the season run on.
    app.inspect(0, 0);
    app.inspect(1, 0);
    app.inspect(3, 0);
    app.inspect(3, 1);
    term.draw(|f| bee_simulator::ui::render(f, &app)).unwrap();
    dump(
        &term,
        "After one round of visits (note the hours the round cost)",
    );

    for _ in 0..(TICKS_PER_DAY * 6) {
        app.tick();
    }
    // Revisit two of them, establishing a trend; fit gear to two others.
    app.inspect(0, 0);
    app.inspect(3, 0);
    app.apiaries[1].hives[0].obs.scale = true;
    app.apiaries[3].hives[1].obs.counter = true;
    term.draw(|f| bee_simulator::ui::render(f, &app)).unwrap();
    dump(
        &term,
        "Six days on: revisits give trends, a scale and a counter are fitted",
    );

    for _ in 0..(TICKS_PER_DAY * 9) {
        app.tick();
    }
    term.draw(|f| bee_simulator::ui::render(f, &app)).unwrap();
    dump(
        &term,
        "Nine more days with nobody looking - beliefs decay, the scale does not",
    );
}
