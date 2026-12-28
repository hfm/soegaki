# soegaki

<p align="center">
  <img src="assets/soegaki.webp" alt="A smiling orange pushpin writing a note" width="240">
</p>

soegaki fills in missing descriptions and tags on Pinboard bookmarks using OpenAI and the bookmarked page.

## Install

Download a binary from [Releases](https://github.com/hfm/soegaki/releases), or use the Linux container image at `ghcr.io/hfm/soegaki:<version>`.

## Configure

| Environment variable | Value |
| --- | --- |
| `PINBOARD_FEED_URLS` | One or more Pinboard HTTPS JSON feed URLs, separated by spaces or newlines. |
| `PINBOARD_API_TOKEN` | Pinboard API token for `run`. |
| `OPENAI_API_KEY` | OpenAI API key for `preview` and `run`. |
| `OPENAI_MODEL` | OpenAI model with Structured Outputs support. |
| `PINBOARD_SINCE` | Optional RFC 3339 lower bound on bookmark save time. |

## Usage

```sh
soegaki plan                              # Count bookmarks with missing fields
soegaki preview URL_OR_FILE               # Suggest a description and tags for one article
soegaki run --limit 1                     # Review suggestions for one bookmark
soegaki run --apply --limit 1             # Apply suggestions to one bookmark
```

`preview` and `run` send extracted article text to OpenAI. `run --apply` fills empty fields and preserves existing descriptions and tags.
