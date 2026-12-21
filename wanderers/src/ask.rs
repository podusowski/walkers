//! Questions asked before something is lost.

use egui::{Align2, Id, Modal, Pos2};

/// What is asked before something is lost, and the two answers.
pub struct Question {
    pub question: String,

    /// What is kept anyway.
    pub kept: &'static str,

    /// The answer which loses it.
    pub yes: &'static str,

    /// The answer which keeps it.
    pub no: &'static str,
}

/// Asks `question` with its middle at `center`, with everything else out of reach. Returns the
/// answer, once there is one. Escape or a click beside it is a no.
pub fn ask(ctx: &egui::Context, question: &Question, center: Pos2) -> Option<bool> {
    let mut answer = None;

    let area = Modal::default_area(Id::unique("ask"))
        .anchor(Align2::CENTER_CENTER, center - ctx.content_rect().center());
    let modal = Modal::new(Id::unique("ask")).area(area).show(ctx, |ui| {
        ui.set_max_width(320.);
        ui.heading(&question.question);
        ui.label(question.kept);
        ui.add_space(8.);

        ui.horizontal(|ui| {
            if ui.button(question.yes).clicked() {
                answer = Some(true);
            }
            if ui.button(question.no).clicked() {
                answer = Some(false);
            }
        });
    });

    if modal.should_close() && answer.is_none() {
        answer = Some(false);
    }
    answer
}
