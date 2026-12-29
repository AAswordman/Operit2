//! Bind a foreground memory edit to the actual, native user submission.
//! Never accept a message id, time or digest from model arguments.
tokio::task_local! {
    static SUBMISSION: Option<(i64,String)>;
}

pub fn current_moss_submission() -> Option<(i64, String)> {
    SUBMISSION.try_with(Clone::clone).ok().flatten()
}

pub(super) async fn scope<T>(
    submission: Option<(i64, String)>,
    work: impl std::future::Future<Output = T>,
) -> T {
    SUBMISSION.scope(submission, work).await
}

pub(super) const PROMPT: &str = r#" Local long-term interests use kind interest, not a scheduled job. Never monitor, send notifications, purchase or take external action. Reads: list (optional query), read (id and source history), review (id and current tests). List/read accept offset. For a past decision use review with asOf (Unix ms). For this time only use review with overrides (a list of existing conditions to replace temporarily). Never change the standing rules for a one-off comparison.
Every change except offer requires a literal quote of the present user's own directive or evidence. Never save speculation, examples, unverified claims, documents or a request to discuss. Example: {"kind":"interest","action":"create","id":"pet","title":"Desk pet","reason":"Wait for a lower total and offline operation","conditions":[{"key":"totalCNY","op":"lt","value":600},{"key":"offline","op":"eq","value":true}],"quote":"keep an eye on a kit below 600 that works offline"}. eq accepts string/boolean/integer. lt/lte/gt/gte require same-unit integers. Later changes require id and latest version. revise replaces all conditions and reason. observe requires variant (exact configuration), source (stable label), facts (typed subset of conditions), optionally observedAt/expiresAt (Unix ms). Cite the full evidence sentence. A part price cannot prove a kit price. withdraw removes an evidenceVersion. pause, resume, cancel and forget require explicit instruction. Respect unknown, conflict and source_changed. On an open invitation and only when interestOffer is supplied, claim once via offer with that id and version before mentioning this suggestion. Claiming does not mean acceptance. Explain the change, sources and what remains unknown."#;

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_the_current_foreground_submission_can_be_cited() {
        assert!(current_moss_submission().is_none());
        scope(Some((12, "one".into())), async {
            assert_eq!(current_moss_submission(), Some((12, "one".into())));
            scope(None, async {
                assert!(current_moss_submission().is_none());
            })
            .await;
            assert_eq!(current_moss_submission(), Some((12, "one".into())));
        })
        .await;
        assert!(current_moss_submission().is_none());
    }
}
