# Security policy

manwiseOS gives an AI assistant full access to a real machine, so security issues matter a lot here.

## Reporting a vulnerability

Please do **not** open a public issue for a security problem.

Report it privately through GitHub: open the repository's **Security** tab and choose
**Report a vulnerability**. Include what you found, how to reproduce it, and its impact.

We aim to reply within 7 days.

## What counts as a security issue

For example:

- The assistant runs a risky action (delete, install, reboot, network change) without asking the user.
- The assistant keeps running tools after a person has taken control through the UI.
- An API key is leaked: written to a log, sent to an LLM, or readable by other users.
- A way to make the assistant run commands for someone who is not the machine's user.

## Supported versions

The project is in early development. Only the latest code on `main` gets security fixes.
