use super::*;
use std::collections::BTreeSet;

fn key(parts: &[&str]) -> Result<String, Error> {
    Ok(nanocode_digest::blake3(&serde_json::to_vec(parts)?)
        .to_hex()
        .to_string())
}

pub fn inference_id(source: &str, excerpt: &str, document: &str) -> Result<String, Error> {
    key(&["inference-v1", source, excerpt, document])
}

pub fn correction_id(
    scope: &crate::Scope,
    source: &str,
    excerpt: &str,
    document: &str,
    target: &LearningTarget,
) -> Result<String, Error> {
    key(&[
        "correction-v1",
        &serde_json::to_string(scope)?,
        source,
        excerpt,
        document,
        &serde_json::to_string(target)?,
    ])
}

pub(super) fn sweep(state: &mut DeskState, now: i64) -> Result<(), Error> {
    let mut new_candidates = 0;
    let mut new_attention = 0;
    let mut active_tasks = BTreeSet::new();
    if state.learning_enabled {
        for candidate in state
            .candidates
            .values_mut()
            .filter(|c| c.inference.is_none())
        {
            candidate.current = false;
        }
    }
    for source in state.sources.values() {
        if source.origin.is_some() {
            continue;
        }
        if state.learning_enabled {
            for (title, excerpt) in sections(source) {
                let id = key(&[&source.id, &title, &excerpt])?;
                if let Some(candidate) = state.candidates.get_mut(&id) {
                    candidate.current = true;
                } else {
                    state.candidates.insert(
                        id.clone(),
                        LearningCandidate {
                            id,
                            source: source.id.clone(),
                            source_revision: source.revision,
                            title,
                            excerpt,
                            observed_at_ms: source.imported_at_ms,
                            current: true,
                            inference: None,
                            target: None,
                            state: LearningState::Proposed,
                        },
                    );
                    new_candidates += 1;
                }
            }
        }
        if state.attention_enabled {
            for (line, title) in tasks(&source.content) {
                let id = key(&[&source.id, &title])?;
                active_tasks.insert(id.clone());
                let origin = AttentionOrigin::Source {
                    source: source.id.clone(),
                    revision: source.revision,
                    line,
                };
                if let Some(item) = state.attention.get_mut(&id) {
                    item.origin = origin;
                    if matches!(item.state, AttentionState::Withdrawn) {
                        item.state = AttentionState::Open;
                        new_attention += 1;
                    }
                } else {
                    state.attention.insert(
                        id.clone(),
                        AttentionItem {
                            id,
                            title,
                            origin,
                            created_at_ms: now,
                            due_at_ms: None,
                            state: AttentionState::Open,
                        },
                    );
                    new_attention += 1;
                }
            }
        }
    }
    if state.attention_enabled {
        for item in state.attention.values_mut() {
            if matches!(item.origin, AttentionOrigin::Source { .. })
                && !active_tasks.contains(&item.id)
            {
                item.state = AttentionState::Withdrawn;
            }
        }
    }
    state.last_sweep = Some(SweepReceipt {
        completed_at_ms: now,
        imported_sources: state
            .sources
            .values()
            .filter(|source| source.origin.is_none())
            .count(),
        source_revisions: state
            .sources
            .iter()
            .map(|(id, source)| (id.clone(), source.revision))
            .collect(),
        learning_ran: state.learning_enabled,
        attention_ran: state.attention_enabled,
        new_candidates,
        new_attention,
    });
    Ok(())
}

fn fence(line: &str) -> Option<(char, usize, bool)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let ch = trimmed.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|c| *c == ch).count();
    (count >= 3).then_some((ch, count, trimmed[count..].trim().is_empty()))
}

fn tasks(text: &str) -> Vec<(usize, String)> {
    let mut result = Vec::new();
    let mut code = None;
    for (index, line) in text.lines().enumerate() {
        if let Some((ch, count, closes)) = fence(line) {
            if closes && code.is_some_and(|(open, length)| open == ch && count >= length) {
                code = None;
            } else if code.is_none() {
                code = Some((ch, count));
            }
            continue;
        }
        if code.is_some() {
            continue;
        }
        let trimmed = line.trim_start_matches(' ');
        if line.len() - trimmed.len() > 3 {
            continue;
        }
        let line = trimmed;
        if let Some(title) = ["- [ ] ", "* [ ] ", "+ [ ] "]
            .iter()
            .find_map(|prefix| line.strip_prefix(prefix))
            && !title.trim().is_empty()
        {
            result.push((index + 1, title.trim().to_owned()));
        }
    }
    result
}

fn sections(source: &Source) -> Vec<(String, String)> {
    let mut result = Vec::new();
    let mut title = source.title.clone();
    let mut content = String::new();
    let mut code = None;
    for line in source.content.lines() {
        if let Some((ch, count, closes)) = fence(line) {
            if closes && code.is_some_and(|(open, length)| open == ch && count >= length) {
                code = None;
            } else if code.is_none() {
                code = Some((ch, count));
            }
        }
        let heading = if code.is_none() {
            let level = line.chars().take_while(|ch| *ch == '#').count();
            (level > 0 && level <= 6 && line.as_bytes().get(level) == Some(&b' '))
                .then(|| line[level + 1..].trim())
        } else {
            None
        };
        if let Some(heading) = heading {
            if !content.trim().is_empty() {
                result.push((title, content.trim().to_owned()));
            }
            title = heading.to_owned();
            content = String::new();
        } else {
            content.push_str(line);
            content.push('\n');
        }
    }
    if !content.trim().is_empty() {
        result.push((title, content.trim().to_owned()));
    }
    result
}
