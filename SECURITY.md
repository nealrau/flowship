# Security Policy

## Supported versions

FlowShip is a preview. Security fixes go into:

| Version | Supported |
| --- | --- |
| Latest stable release (`master`) | Yes |
| Latest dev build (`dev`) | Yes, best effort |
| Older releases | No. Please update. |

## Reporting a vulnerability

Please report vulnerabilities privately. Do not open a public issue.

Use GitHub Security Advisories for the repository `nealrau/flowship`:
https://github.com/nealrau/flowship/security/advisories/new

Include what you found, how to reproduce it, the FlowShip version and channel, and your macOS or Windows version. We will acknowledge your report as soon as we can, keep you updated, and credit you in the fix if you would like.

## What FlowShip promises

These are design commitments, and a break in any of them is worth reporting:

- API keys live only in the macOS Keychain. They are not written to config files, logs, or the repository.
- The Agent never types passwords. It asks before installing, deleting, sending, spending, or changing settings.
- Scribe never reads from or types into secure fields, such as password inputs.
- There is no telemetry. FlowShip does not send usage analytics.
- Speech models are downloaded on first use, and speech recognition runs on your machine.

## Scope

In scope: the FlowShip app, its update mechanism and release pipeline, and the website source in this repository.

Out of scope: vulnerabilities in third-party services you connect with your own keys, the macOS or Windows operating systems themselves, and issues that need an attacker to already control your machine.

Preview builds are not yet notarized by Apple. That is known and documented in [docs/install.md](docs/install.md), and is not a vulnerability.
