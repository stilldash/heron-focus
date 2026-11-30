# Security Policy

## Supported versions

Only the latest release receives security fixes.

## Reporting a vulnerability

Please **do not** open a public issue for security problems.

Report privately through GitHub:
[Report a vulnerability](https://github.com/stilldash/heron-focus/security/advisories/new).

Include what you found, how to reproduce it, and the impact you expect. You'll get an
acknowledgement within a few days, and we'll keep you updated until a fix ships.
We're happy to credit you in the release notes unless you prefer otherwise.

## Scope

Heron Focus runs locally, has no server component and sends no data over the network.
Relevant reports include, for example: ways for another local process to abuse Heron
Focus to terminate arbitrary applications, unsafe handling of the settings or stats files,
or problems in the update and release pipeline.
