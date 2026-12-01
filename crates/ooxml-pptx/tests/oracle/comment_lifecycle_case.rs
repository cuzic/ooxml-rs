use ooxml_pptx::{AuthorIdentity, CommentAuthor, NewComment, Presentation};
use std::time::{Duration, UNIX_EPOCH};

pub fn lifecycle_cases(out: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    use ooxml_pptx::CommentId;

    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../reference/fixtures/pptx/project/powerpoint-shape-comment.pptx");
    let mut deck = Presentation::open(source)?;
    let thread = {
        let view = deck.deck()?;
        let comments = view.slide(0)?.comments()?;
        CommentId::parse(comments[0].id.ok_or("missing thread id")?).ok_or("invalid thread id")?
    };
    let mut cases = vec![];
    let author = CommentAuthor {
        name: "山田 花子".into(),
        identity: AuthorIdentity::Account {
            user_id: "oracle@example.com".into(),
            provider_id: "AD".into(),
        },
        initials: None,
    };
    let before = deck.to_bytes()?;
    let reply = deck.reply_to_comment(
        0,
        &thread,
        NewComment {
            author,
            text: "First reply\r\nNext line\u{b}continued".into(),
            created: Some(UNIX_EPOCH + Duration::from_millis(1_794_822_645_123)),
            lang: Some("ja-JP".into()),
        },
    )?;
    cases.push(("reply", reply.clone(), before, deck.to_bytes()?));

    for (operation, id) in [
        ("edit", &reply),
        ("resolve", &thread),
        ("unresolve", &thread),
        ("delete-reply", &reply),
        ("delete-thread", &thread),
    ] {
        let before = deck.to_bytes()?;
        match operation {
            "edit" => deck.set_comment_text(0, id, "Edited reply\r\nLine\u{b}continued")?,
            "resolve" => deck.set_comment_resolved(0, id, true)?,
            "unresolve" => deck.set_comment_resolved(0, id, false)?,
            "delete-reply" | "delete-thread" => deck.delete_comment(0, id)?,
            _ => unreachable!(),
        }
        cases.push((operation, id.clone(), before, deck.to_bytes()?));
    }
    let mut manifest = Vec::new();
    for (operation, id, before, after) in cases {
        std::fs::write(
            out.join(format!("lifecycle-{operation}.input.pptx")),
            before,
        )?;
        std::fs::write(out.join(format!("lifecycle-{operation}.pptx")), after)?;
        manifest.push((operation, thread.as_str(), id.as_str().to_owned()));
    }
    std::fs::write(
        out.join("comment-lifecycle.json"),
        serde_json::to_vec(&manifest)?,
    )?;
    Ok(())
}
