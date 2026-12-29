use crate::{
    R, article, candidates, extract,
    pinboard::{Bookmark, Pinboard},
    preview, var,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub fn run(args: &[String]) -> R<()> {
    let mut apply = false;
    let mut limit = None;
    let mut url = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--apply" if !apply => apply = true,
            "--limit" if limit.is_none() => {
                limit = Some(
                    args.next()
                        .and_then(|value| value.parse::<usize>().ok())
                        .filter(|&value| value > 0)
                        .ok_or("--limit requires a positive integer")?,
                );
            }
            "--url" if url.is_none() => {
                url = Some(
                    args.next()
                        .filter(|value| !value.is_empty() && !value.starts_with('-'))
                        .ok_or("--url requires a bookmark URL")?,
                );
            }
            _ => return Err("Usage: soegaki run [--apply] [--limit N | --url URL]".into()),
        }
    }

    if url.is_some() && limit.is_some() {
        return Err("--url and --limit cannot be used together".into());
    }

    let mut pinboard;
    let candidates: Vec<_> = if let Some(url) = url {
        pinboard = Pinboard::new(var("PINBOARD_API_TOKEN")?)?;
        let lookup = pinboard.lookup(url)?;
        let bookmark = Bookmark::from_lookup(&lookup, url)?
            .ok_or("No Pinboard bookmark matches the specified URL")?;
        let missing = bookmark.missing();
        if !missing.description && !missing.tags {
            println!("The bookmark already has a description and tags.");
            return Ok(());
        }
        vec![(url.as_str().to_owned(), missing)]
    } else {
        let candidates: Vec<_> = candidates(&[])?
            .into_iter()
            .filter(|(_, missing)| missing.description || missing.tags)
            .take(limit.unwrap_or(usize::MAX))
            .collect();
        if candidates.is_empty() {
            println!("No candidates in the configured feeds.");
            return Ok(());
        }
        pinboard = Pinboard::new(var("PINBOARD_API_TOKEN")?)?;
        candidates
    };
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
        let suggestion = preview(&body, &known_tags)?;
        let latest = pinboard.lookup(url)?;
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
