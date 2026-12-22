---
updated_date: '2026-12-22T00:04:46Z'
id: decision-0022
title: 'Terminal frontend: panics, reconnection, and logging failures'
date: '2026-12-21T18:49:50Z'
status: accepted
---
## Context

<!-- SECTION:CONTEXT:BEGIN -->
The frontend must restore the terminal after a panic in itself or in the session, must not reconnect for ever to a session that has ended, and cannot write to standard error while it runs. ratatui's own panic hook restores for a panic on any thread, after which the frontend would draw over the restored screen.
<!-- SECTION:CONTEXT:END -->

## Decision

<!-- SECTION:DECISION:BEGIN -->
A custom panic hook restores at once only for the drawing thread and holds other threads' reports until the screen is restored. A connection closed after its welcome is opened again; one closed before its welcome ends the frontend. If the log file cannot be opened the game runs without logs and says so.
<!-- SECTION:DECISION:END -->

## Consequences

<!-- SECTION:CONSEQUENCES:BEGIN -->
The frontend owns the terminal setup instead of using ratatui::init. A session that welcomed and then dropped every connection would be retried each time, which no current session does.
<!-- SECTION:CONSEQUENCES:END -->

