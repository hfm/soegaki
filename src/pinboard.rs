use crate::{Missing, R, client, date};
use reqwest::{StatusCode, blocking::Client};
use serde_json::Value;
use std::time::{Duration, Instant};

pub struct Pinboard {
    client: Client,
    token: String,
    last_request: Option<Instant>,
}

pub struct Bookmark<'a> {
    url: &'a str,
    title: &'a str,
    description: &'a str,
    tags: &'a str,
    saved: &'a str,
    shared: &'a str,
    unread: &'a str,
}

impl Pinboard {
    pub fn new(token: String) -> R<Self> {
        Ok(Self {
            client: client()?,
            token,
            last_request: None,
        })
    }

    fn request(&mut self, method: &str, fields: &[(&str, &str)]) -> R<Value> {
        let mut retries = if matches!(method, "posts/get" | "tags/get") {
            2
        } else {
            0
        };
        let response = loop {
            if let Some(last) = self.last_request {
                std::thread::sleep(Duration::from_millis(3100).saturating_sub(last.elapsed()));
            }
            self.last_request = Some(Instant::now());
            // Pinboard v1 authenticates in the query. Keep URLs and raw errors out of logs.
            let result = self
                .client
                .get(format!("https://api.pinboard.in/v1/{method}"))
                .query(&[("auth_token", self.token.as_str()), ("format", "json")])
                .query(fields)
                .send();
            match result {
                Ok(response) => break response,
                Err(error) => {
                    let reason = if error.is_timeout() {
                        "timed out"
                    } else if error.is_connect() {
                        "connection failed"
                    } else {
                        "request failed"
                    };
                    if retries == 0 || error.is_builder() {
                        return Err(format!("Pinboard {method} {reason}"));
                    }
                    retries -= 1;
                    eprintln!("Pinboard {method} {reason}. Retrying.");
                }
            }
        };
        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err("Pinboard rate limit reached. Try again later.".into());
        }
        if !status.is_success() {
            return Err(format!(
                "Pinboard {method} returned HTTP {}",
                status.as_u16()
            ));
        }
        response
            .json()
            .map_err(|_| format!("Invalid Pinboard {method} response"))
    }

    pub fn lookup(&mut self, url: &str) -> R<Value> {
        self.request("posts/get", &[("url", url)])
    }

    pub fn known_tags(&mut self) -> R<String> {
        let value = self.request("tags/get", &[])?;
        let tags = value.as_object().ok_or("Expected Pinboard tag counts")?;
        if !tags
            .values()
            .all(|count| count.is_u64() || count.as_str().is_some_and(|s| s.parse::<u64>().is_ok()))
        {
            return Err("Expected Pinboard tag counts".into());
        }
        Ok(tags
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" "))
    }

    pub fn replace(
        &mut self,
        bookmark: &Bookmark<'_>,
        description: Option<&str>,
        tags: Option<&str>,
    ) -> R<()> {
        let value = self.request("posts/add", &bookmark.fields(description, tags))?;
        if value["result_code"] != "done" {
            return Err("Pinboard did not confirm the bookmark update".into());
        }
        Ok(())
    }
}

impl<'a> Bookmark<'a> {
    pub fn from_lookup(value: &'a Value, url: &str) -> R<Option<Self>> {
        let posts = value["posts"]
            .as_array()
            .ok_or("Expected a Pinboard bookmark list")?;
        let mut matches = posts
            .iter()
            .filter(|post| post["href"].as_str() == Some(url));
        let Some(post) = matches.next() else {
            return Ok(None);
        };
        if matches.next().is_some() {
            return Err("Pinboard returned duplicate matches for the bookmark".into());
        }
        let required = |name: &str| {
            post[name]
                .as_str()
                .ok_or_else(|| format!("Missing Pinboard field: {name}"))
        };
        let saved = required("time")?;
        date(saved).map_err(|_| "Invalid Pinboard save time")?;
        let shared = required("shared")?;
        let unread = required("toread")?;
        if !matches!(shared, "yes" | "no") || !matches!(unread, "yes" | "no") {
            return Err("Invalid Pinboard visibility or read status".into());
        }
        Ok(Some(Self {
            url: required("href")?,
            title: required("description")?,
            description: required("extended")?,
            tags: post
                .get("tags")
                .or_else(|| post.get("tag"))
                .and_then(Value::as_str)
                .ok_or("Missing Pinboard field: tags")?,
            saved,
            shared,
            unread,
        }))
    }

    pub fn missing(&self) -> Missing {
        Missing {
            description: self.description.trim().is_empty(),
            tags: self.tags.trim().is_empty(),
        }
    }

    fn fields(
        &self,
        description: Option<&'a str>,
        tags: Option<&'a str>,
    ) -> [(&'static str, &'a str); 8] {
        [
            ("url", self.url),
            ("description", self.title),
            ("extended", description.unwrap_or(self.description)),
            ("tags", tags.unwrap_or(self.tags)),
            ("dt", self.saved),
            ("shared", self.shared),
            ("toread", self.unread),
            ("replace", "yes"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn replacement_preserves_existing_metadata() {
        let url = "https://example.org/";
        let lookup = json!({"posts":[{"href":url,"description":"Title","extended":"","tags":"ruby aws","time":"2026-12-29T00:00:00Z","shared":"yes","toread":"yes"}]});
        let bookmark = Bookmark::from_lookup(&lookup, url).unwrap().unwrap();
        assert_eq!(
            bookmark.missing(),
            Missing {
                description: true,
                tags: false
            }
        );
        assert_eq!(
            bookmark.fields(Some("note"), None),
            [
                ("url", url),
                ("description", "Title"),
                ("extended", "note"),
                ("tags", "ruby aws"),
                ("dt", "2026-12-29T00:00:00Z"),
                ("shared", "yes"),
                ("toread", "yes"),
                ("replace", "yes")
            ]
        );
        assert!(
            Bookmark::from_lookup(&lookup, "https://example.net/")
                .unwrap()
                .is_none()
        );
    }
}
