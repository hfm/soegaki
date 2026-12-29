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
| `PINBOARD_FEED_URLS` | One or more Pinboard HTTPS JSON feed URLs, separated by whitespace. Required for feed runs. |
| `PINBOARD_API_TOKEN` | Pinboard API token. |
| `OPENAI_API_KEY` | OpenAI API key. |
| `OPENAI_MODEL` | OpenAI model with Structured Outputs support. |

## Usage

```sh
soegaki run --apply
soegaki run --url https://example.org/a --url https://example.org/b
```

Without `--url`, soegaki processes bookmarks from the configured feeds. It sends extracted article text to OpenAI and prints suggestions by default. Add `--apply` to fill empty descriptions and tags.
