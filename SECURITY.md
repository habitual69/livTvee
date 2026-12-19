# Security policy

## Supported versions

Security fixes are made for the latest release only. Please update before reporting.

## Reporting a vulnerability

**Please don't open a public issue for security problems.**

Report privately through GitHub's private vulnerability reporting: open the repository's
**Security** tab and choose **Report a vulnerability**. Include:

- what the problem is and what an attacker could do with it,
- the steps or a proof of concept to reproduce it,
- the livTvee version and your Windows version.

Remove tokens, phone numbers and other personal data from anything you attach. Logs can contain
channel URLs, so review them first.

What to expect:

- an acknowledgement within **7 days**,
- an assessment and a planned fix date within **30 days** for confirmed issues,
- credit in the release notes, if you'd like it, once the fix ships.

## Scope

In scope:

- the local proxy (`127.0.0.1`), for example reachability from other machines or other local
  users, request forgery, or leaking upstream tokens,
- storage of JioTV session tokens (`credentials.json`),
- injection into the embedded player pages (HTML or JavaScript built from channel or programme
  data),
- parsing of untrusted catalogue, M3U, XMLTV or manifest data that crashes the app or worse,
- anything that would let a malicious stream or playlist run code.

Out of scope:

- vulnerabilities in the third-party services themselves (Samsung, Jio, iptv-org, stream hosts);
  report those to the service,
- the content of third-party streams and playlists,
- problems that require an attacker who already controls the user's Windows account.

## How livTvee protects you

- The proxy binds to `127.0.0.1` only, and its URLs use opaque ids, so upstream tokens never
  appear in them.
- JioTV tokens stay in your Windows profile folder and are deleted when you sign out.
- livTvee sends no telemetry and contacts only the services you use.
- Channel and programme text is HTML-escaped before it goes into the player page.
