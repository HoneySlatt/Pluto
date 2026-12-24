# 0096. The images of a pull request: its forge's load, the others wait

- Status: Accepted; applies [0072](0072-privacy-secrets-and-the-sandbox.md) (what loads by itself) to [0089](0089-the-pull-request-in-the-right-panel.md)
- Date: 2026-12-24

## Context

Anyone may write in a pull request of a public project, and put there an image that any site hosts.
Fetching it tells that site the machine's address and when the page was read.
[ADR-0072](0072-privacy-secrets-and-the-sandbox.md) lets an answer's image load by itself only when
the owner gave its exact address, and says nothing of a forge's pages.

## Decision

- An image that the pull request's own forge hosts loads by itself, people's pictures included: the
  forge knows already that the page is read. For GitHub, its uploads and
  `githubusercontent.com`; for GitLab and Forgejo, the pull request's own host.
- Any other image waits for a click, which loads that one alone. Its frame names its site.
- A redirect out of the forge's hosts waits too. No token, cookie or referrer goes with a request.
- The issues' page follows the same rule.

## Alternatives considered

- **Every image waits for a click**, the safest: people's pictures and screenshots, most of what is
  there, would each cost a click for little gain.
- **Every image loads**, as in T3 Code: a stranger learns when and from where the owner reads.

## Consequences

- An upload of a private project, which asks for the forge's cookie, opens in the browser.
- The list of hosts is kept with the forges: a new forge says its own.

## Validation and reconsideration

Tests hold addresses that only look like a forge's. Reconsider if a forge serves strangers' images
from its hosts without a copy of its own.
