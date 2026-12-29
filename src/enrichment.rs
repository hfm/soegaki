use crate::{
    R, article, extract, feed_candidates,
    pinboard::{Bookmark, Pinboard},
    suggest, var,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub const USAGE: &str = "Usage: soegaki run [--apply] [--url URL ...]";

fn parse_args(args: &[String]) -> R<(bool, Vec<&str>)> {
    let mut apply = false;
    let mut urls = Vec::new();
    let mut seen = BTreeSet::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--apply" if !apply => apply = true,
            "--url" => {
                let url = args
                    .next()
                    .map(String::as_str)
                    .filter(|url| !url.trim().is_empty() && !url.starts_with('-'))
                    .ok_or("--url requires a bookmark URL")?;
                if seen.insert(url) {
                    urls.push(url);
                }
            }
            _ => return Err(USAGE.into()),
        }
    }
    Ok((apply, urls))
}

pub fn run(args: &[String]) -> R<()> {
    let (apply, urls) = parse_args(args)?;
    let mut candidates: Vec<_> = if urls.is_empty() {
        feed_candidates()?
            .into_iter()
            .filter(|(_, missing)| missing.description || missing.tags)
            .collect()
    } else {
        Vec::new()
    };
    if urls.is_empty() && candidates.is_empty() {
        println!("No candidates in the configured feeds.");
        return Ok(());
    }

    let mut pinboard = Pinboard::new(var("PINBOARD_API_TOKEN")?)?;
    if !urls.is_empty() {
        for (index, url) in urls.into_iter().enumerate() {
            let lookup = pinboard.lookup(url)?;
            let Some(bookmark) = Bookmark::from_lookup(&lookup, url)? else {
                eprintln!("URL {} skipped: No exact Pinboard match", index + 1);
                continue;
            };
            let missing = bookmark.missing();
            if missing.description || missing.tags {
                candidates.push((url.to_owned(), missing));
            }
        }
        if candidates.is_empty() {
            println!("No matching bookmarks with missing descriptions or tags.");
            return Ok(());
        }
    }
    var("OPENAI_API_KEY")?;
    var("OPENAI_MODEL")?;
    let known_tags = if candidates.iter().any(|(_, missing)| missing.tags) {
        pinboard.known_tags()?
    } else {
        String::new()
    };

    let mut proposed = 0;
    let mut updated = 0;
    let mut skipped = 0;
    for (index, (url, candidate)) in candidates.iter().enumerate() {
        let body = match article::fetch(url).and_then(|html| extract(&html)) {
            Ok(body) => body,
            Err(error) => {
                eprintln!("Candidate {} skipped: {error}", index + 1);
                skipped += 1;
                continue;
            }
        };
        let Some(suggestion) = suggest(&body, &known_tags)?.filter(usable_suggestion) else {
            eprintln!("Candidate {} skipped: No usable suggestion", index + 1);
            skipped += 1;
            continue;
        };
        let latest = pinboard
            .lookup(url)
            .map_err(|error| format!("Candidate {}: {error} (updated={updated})", index + 1))?;
        let Some(bookmark) = Bookmark::from_lookup(&latest, url)? else {
            skipped += 1;
            continue;
        };
        let missing = bookmark.missing();
        let description = if candidate.description && missing.description {
            Some(
                suggestion["description"]
                    .as_str()
                    .map(str::trim)
                    .filter(|text| !text.is_empty() && text.chars().count() <= 2000)
                    .ok_or("OpenAI did not return a usable bookmark description")?,
            )
        } else {
            None
        };
        let tags = if candidate.tags && missing.tags {
            Some(suggested_tags(&suggestion)?)
        } else {
            None
        };
        if description.is_none() && tags.is_none() {
            skipped += 1;
            continue;
        }
        if apply {
            pinboard.replace(&bookmark, description, tags.as_deref())?;
            updated += 1;
        } else {
            println!(
                "{}",
                json!({"candidate": index + 1, "description": description, "tags": tags})
            );
            proposed += 1;
        }
    }
    println!(
        "candidates={} proposed={proposed} updated={updated} skipped={skipped}",
        candidates.len()
    );
    Ok(())
}

fn usable_suggestion(suggestion: &Value) -> bool {
    if suggestion["status"] != "ok" {
        return false;
    }

    // Catch common refusal text even if the model incorrectly reported success.
    let description = suggestion["description"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .replace('’', "'");
    ![
        "i can't access",
        "i cannot access",
        "i'm unable to access",
        "i couldn't access",
        "i can't provide",
        "i cannot provide",
        "リンク先にアクセスできません",
        "記事にアクセスできません",
        "本文を確認できません",
    ]
    .iter()
    .any(|prefix| description.starts_with(prefix))
}

fn suggested_tags(suggestion: &Value) -> R<String> {
    let values = suggestion["tags"]
        .as_array()
        .ok_or("OpenAI did not return a tag list")?;
    if !(1..=5).contains(&values.len()) {
        return Err("Expected one to five suggested tags".into());
    }
    let mut tags = Vec::new();
    let mut seen = BTreeSet::new();
    for value in values {
        let tag = value
            .as_str()
            .filter(|tag| {
                !tag.is_empty()
                    && !tag.contains(|c: char| c.is_whitespace() || c.is_control() || c == ',')
            })
            .ok_or("OpenAI returned an invalid tag")?;
        if seen.insert(tag) {
            tags.push(tag);
        }
    }
    Ok(tags.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unavailable_suggestions_and_refusal_text() {
        assert!(!usable_suggestion(&json!({"status": "unavailable"})));
        assert!(!usable_suggestion(&json!({
            "status": "ok",
            "description": "I can’t access the linked article, so I can’t provide an accurate summary or relevant tags."
        })));
        assert!(usable_suggestion(&json!({
            "status": "ok",
            "description": "記事へのアクセス制御の実装を解説する。"
        })));
    }

    #[test]
    fn repeat_url_keeps_first_occurrence_and_order() {
        let args = [
            "--url",
            "https://example.org/b",
            "--url",
            "https://example.org/a",
            "--apply",
            "--url",
            "https://example.org/b",
        ]
        .map(str::to_owned);
        let expected = vec!["https://example.org/b", "https://example.org/a"];
        assert_eq!(parse_args(&args), Ok((true, expected)));
        assert!(parse_args(&["--url".to_owned(), "--apply".to_owned()]).is_err());
    }
}
