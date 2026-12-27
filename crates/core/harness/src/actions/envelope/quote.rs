use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuoteBoundary {
    DatedReply,
    ForwardedHeader,
    OriginalMessage,
    Divider,
}

fn dated(text: &str) -> bool {
    text.as_bytes()
        .windows(4)
        .any(|digits| digits.iter().all(u8::is_ascii_digit))
}

fn wrote(line: &str, rest: &str) -> bool {
    let Some(on) = line.trim_start().strip_prefix("On ") else {
        return false;
    };
    let Some(year) = on
        .as_bytes()
        .windows(4)
        .rposition(|digits| digits.iter().all(u8::is_ascii_digit))
    else {
        return false;
    };
    let tail = &rest[line.len() - on.len() + year + 4..];
    let mut units = 0;
    for (start, ch) in tail.char_indices() {
        if units > 200 {
            break;
        }
        if let Some(suffix) = tail[start..].strip_prefix("wrote:") {
            return suffix
                .split_once('\n')
                .is_some_and(|(space, _)| space.trim().is_empty());
        }
        units += ch.len_utf16();
    }
    false
}

fn boundary(line: &str, rest: &str) -> Option<QuoteBoundary> {
    let text = line.trim();
    if text.len() >= 3 && text.bytes().all(|b| b == b'_') {
        return Some(QuoteBoundary::Divider);
    }
    if text.starts_with("---")
        && text.ends_with("---")
        && text
            .trim_matches('-')
            .trim()
            .eq_ignore_ascii_case("original message")
    {
        return Some(QuoteBoundary::OriginalMessage);
    }
    if line.starts_with("From: ")
        && rest
            .lines()
            .skip(1)
            .take(4)
            .any(|l| l.strip_prefix("Sent: ").is_some_and(dated))
    {
        return Some(QuoteBoundary::ForwardedHeader);
    }
    wrote(line, rest).then_some(QuoteBoundary::DatedReply)
}

pub fn authored_text(body: &str) -> (&str, Option<QuoteBoundary>) {
    for (index, _) in body.match_indices('\n') {
        let rest = &body[index + 1..];
        let Some((line, _)) = rest.split_once('\n') else {
            break;
        };
        if let Some(found) = boundary(line, rest) {
            return (body[..index].trim(), Some(found));
        }
    }
    (body.trim(), None)
}
