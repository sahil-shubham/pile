# Heptabase as a business: pricing, roadmap, platforms, data, sync, community, support, and what users complain about, held against pile

Research for Sahil, 2026-10-28. This is the business slice of `docs/research/heptabase/`. No code or PLAN changes.
Every Heptabase fact links to the page it came from, read on 2026-10-28; counts I made myself say how I made
them. pile facts cite `file:line` in this repo. `[INFERENCE]` marks what I reasoned or estimated but didn't verify.

Sources read in full: the [Public Roadmap](https://wiki.heptabase.com/roadmap) (all ~600 shipped rows back to
2021-05-15) and [Nextup](https://wiki.heptabase.com/roadmap/nextup), plus five Wayback snapshots of Nextup
(2023-09, 2024-07, 2025-01, 2025-08, 2026-03); every yearly
[Version Changelog](https://wiki.heptabase.com/changelog) page (
[2022](https://wiki.heptabase.com/changelog/2022), [2023](https://wiki.heptabase.com/changelog/2023),
[2024](https://wiki.heptabase.com/changelog/2024), [2025](https://wiki.heptabase.com/changelog/2025),
[2026](https://wiki.heptabase.com/changelog/changelog)); [AMA 2024-11](https://wiki.heptabase.com/ama-2024-11);
[AMA 2024-08](https://wiki.heptabase.com/ama-2024-08); the
[Reddit AMA of 2023-10-20](https://www.reddit.com/r/IAmA/comments/17colc2/i_am_alan_chan_cofounder_of_heptabase_a_visual/)
(132 comments, read through the Arctic Shift archive, since reddit.com refuses unauthenticated readers);
[Heptabase 1.0](https://wiki.heptabase.com/version-one) (2023-08-31); the
[2022 Recap](https://medium.com/heptabase/to-heptabase-users-2022-recap-82b1e188ef8c) (via the Medium RSS feed);
the [pricing page](https://heptabase.com/pricing) and its script; the [home page](https://heptabase.com/); the
[Gallery](https://heptabase.com/gallery); 34 articles of the [Help Center](https://support.heptabase.com/en/)
(Intercom); the [YC company page](https://www.ycombinator.com/companies/heptabase); and the 17 busiest threads
of [r/heptabase](https://www.reddit.com/r/heptabase/) (152 posts in total, 2021-12 → 2026-10), including the
[2026-08-11 Community Letter & AMA](https://www.reddit.com/r/heptabase/comments/1vliyvi/heptabase_community_letter_ama/).
Discord membership came from Discord's public invite endpoint for
[their invite](https://discord.gg/KAkXjPX8Yn). Archived pricing came from Wayback copies of heptabase.com
(2022-06, 2024-06).

---

## 0. The short version

1. **They charged from the day they started running servers, and never gave the app away.** Stripe went in on
   2022-01-09, the same release as cross-device sync and cloud backup
   ([roadmap](https://wiki.heptabase.com/roadmap)). No free plan ever, only a 7-day trial (since 1.0, 2023-08-31),
   and since 2025-02 a free *collaborator* seat. Pro is $11.99/month or $107.88/year; early-bird subscribers keep
   their 2022 price forever. AI came in late 2025 as tiers priced by credits: Premium $23.99, Premium+ $71.99.
2. **They run on revenue, and say so as a promise about your notes.** They raised about $1.7M (YC W22, Kleiner
   Perkins, HOF, Moving Capital) and say they have been cash-flow positive since the first year and have "not spent
   any investor money". They present that as a reason to trust them with notes, next to a pledge to open-source
   the app if the company shuts down
   ([help: sustainability](https://support.heptabase.com/en/articles/10364279-business-sustainability-and-data-portability)).
   The team went from 3 to 6 people by 1.0 and to 10 in 2024; it was small on purpose
   ([AMA 2024-08](https://wiki.heptabase.com/ama-2024-08)).
3. **The roadmap is public and specific, but the "Priority 1" list goes stale.** It shows *Working*, *Done
   (internal testing)*, *Nextup* (P1/P2/P3/Backlog) and a *Shipped* table where every row has a date, a version
   and usually a demo video. Some items have stayed on Nextup for years: handwriting, spaced repetition, multiple
   spaces. Users quote those items when they explain why they left (§1.5, §1.9).
4. **They called themselves local-first and then took it back, step by step.** v1 was "a pure local tool". Since
   2022 it has been offline-first with server sync. Then: restoring a cloud backup now goes through support
   (2024-10); local auto-backups ended (2025-12); and since 2025-10 sync can't be turned off, because "switching
   sync is prone to data errors in the current Heptabase architecture"
   ([help](https://support.heptabase.com/en/articles/12625706-why-are-the-cloud-sync-buttons-missing)). Data is
   encrypted only at rest and in transit, not end to end. E2EE "for chosen cards" sits at Priority 2
   ([Nextup](https://wiki.heptabase.com/roadmap/nextup)).
5. **Their sync never settled.** It has two rewrites (2022), "conflict resolution" releases (2023, 2024), "Improve
   sync stability" lines in every year's changelog, and a help article that says a device can wrongly report
   itself synced. Adding collaboration on top of offline-first sync was "way more challenging than we originally
   expected" ([AMA 2024-11](https://wiki.heptabase.com/ama-2024-11)).
6. **Users complain about the same things again and again:** the price (and no regional pricing), privacy (no
   E2EE, no local-only mode), exports that lose the whiteboard, performance on large whiteboards and on the iPad,
   a mobile app that lags behind, long-promised features that keep slipping, and from 2025 on, AI work pushing out
   the basics. In the 2026-08 letter, Alan named "price, design, and product priorities" and committed to one
   quality month every quarter.
7. **For pile**, the most useful lessons:
   - Publish a Heptabase-style dated roadmap and changelog, with an honest "Not now".
   - Give hosted pile Sync a founding price that is kept forever.
   - Write down the promise of what happens to your data when you stop paying.
   - Build a gallery of *skills and day-page setups*, the thing pile's users make (`docs/PLAN-roadmap.md:28-40`).
   - Make self-service recovery, which pile already has, the thing you never need support for.
   - Keep pile's agent opt-in and out of the way, so pile doesn't get the backlash Heptabase's AI pivot got.
   - Keep local-first, which is pile's founding principle (`docs/PLAN-roadmap.md:44-46`, `:57-58`) and the thing
     Heptabase gave up.

---

## 1. What Heptabase does and says (facts)

### 1.1 Company: founders, team, funding, location

| Fact | Source |
|---|---|
| Development began May 2021, company founded September 2021; first name "project-meta", rebranded to Hepta on 2021-11-20 after Facebook became Meta | [Reddit AMA 2023](https://www.reddit.com/r/IAmA/comments/17colc2/i_am_alan_chan_cofounder_of_heptabase_a_visual/), [help: sustainability](https://support.heptabase.com/en/articles/10364279-business-sustainability-and-data-portability), [roadmap](https://wiki.heptabase.com/roadmap) row "Rebrand from Meta → Hepta" |
| YC **Winter 2022**; YC lists team size 10, location Manchester, UK | [YC](https://www.ycombinator.com/companies/heptabase) |
| "We raised nearly $1.7 million in seed funding … in early 2022. However … we have been cash-flow positive since our first year of operation. We have not spent any investor money over the past four years … with 90% of the growth being completely organic." | [help: sustainability](https://support.heptabase.com/en/articles/10364279-business-sustainability-and-data-portability) |
| Revenue "growing at a rate of at least three times each year without any marketing spend" (2023-08) | [Heptabase 1.0](https://wiki.heptabase.com/version-one) |
| "12,000 users in 100+ countries" (2023-10); "three co-founders and three employees. We hired all employees from our user base"; fully remote from day one | [Reddit AMA 2023](https://www.reddit.com/r/IAmA/comments/17colc2/i_am_alan_chan_cofounder_of_heptabase_a_visual/) |
| 3 → 6 people by 1.0 (2023-08); "from 6 to 10 people" (2024-08) | [1.0](https://wiki.heptabase.com/version-one), [AMA 2024-08](https://wiki.heptabase.com/ama-2024-08) |
| "Profitable since 2021 … more cash in the bank than ever and have never needed to raise additional funds" (2026-08-11) | [Community Letter thread](https://www.reddit.com/r/heptabase/comments/1vliyvi/heptabase_community_letter_ama/) |
| Stack: "React + Redux + Electron. I don't think we'll use this tech stack forever" (2023-10) | [Reddit AMA 2023](https://www.reddit.com/r/IAmA/comments/17colc2/i_am_alan_chan_cofounder_of_heptabase_a_visual/) |
| QA: "Aside from some unit tests, we have an employee manually test the entire product before every new launch, and we use blue-green deployment so that the entire team can use the product before we officially release it" | same |

When to grow the team, in Alan's words ([AMA 2024-08](https://wiki.heptabase.com/ama-2024-08)): only when
"(1) We actually need more people to support the current volume of users and the next phase of development. (2)
We have enough recurring revenue to hire more people while maintaining profitability." On scaling early: "one of
the biggest mistakes a startup can make is scaling the team prematurely." The cost showed up in the product:
"From May to August [2024], the majority of our time was spent on interviewing candidates, onboarding new hires
… All this time could have been spent on development"
([AMA 2024-11](https://wiki.heptabase.com/ama-2024-11)).

### 1.2 Timeline of platforms and major features

All dates are from the roadmap's Shipped table and the changelog. ★ marks a platform or business event.

| Date | Event |
|---|---|
| 2021-05-15 | First roadmap rows: whiteboard, create and drag cards (closed alpha) |
| 2021-06-06 | Export all data as Markdown files; restore from `AllData.json` |
| 2021-06-19 | ★ Offline support as a Progressive Web App |
| 2021-08-24 | Import text and Markdown files into the card library |
| 2021-10-12 | ★ Electron app for Mac and Windows (v0.1.0); Firebase accounts |
| 2021-10-21 | ★ Linux (v0.7.2) |
| 2021-11-01 | Auto-backup of `All-Data.json` into a local folder |
| 2021-11-20 | Rebrand Meta → Hepta |
| 2022-01-09 | ★ **Cross-device sync, cloud backup and Stripe billing, all in v0.50.0**; public beta ("almost a year since we launched our public beta", [2022 Recap](https://medium.com/heptabase/to-heptabase-users-2022-recap-82b1e188ef8c)) |
| 2022-03-14 | Sync and image upload for users in China without a VPN |
| 2022-05-14 | Import a Markdown vault |
| 2022-06-24 | Journal |
| 2022-10-23 | ★ **Real-time sync** (v0.211.0): "After almost three months of development … real-time sync across multiple devices" ([changelog 2022](https://wiki.heptabase.com/changelog/2022)) |
| 2022-10-28 | Readwise integration v1 |
| 2022-12-04 | PDF cards, "Access all PDF cards offline" |
| 2023-01-02 | ★ **Web app v1** (app.heptabase.com) |
| 2023-03-01 | ★ **Mobile app v1**, capture only |
| 2023-08-29 | ★ **Full mobile app on the App Store and Google Play** |
| 2023-08-31 | ★ **Heptabase 1.0**: 7-day free trial, new pricing, early-bird pricing closed |
| 2023-09-13 | Per-card version history (whiteboard history followed on 2024-01-18) |
| 2023-09-19 | ★ In-app customer support (Intercom) and subscribing from the web app (v1.8.0) |
| 2023-11-07 | Importers for Notion, Roam and Logseq (beta); Obsidian import fixed in the same release |
| late 2023 | Affiliate program ([help](https://support.heptabase.com/en/articles/10733047-affiliate-program-q-a)) |
| 2024-04-05 | "Better Sync Performance & Conflict Resolution" |
| 2024-04-27 | Export to PDF |
| 2024-05-27 | Web Clipper (browser extension) |
| 2024-08-14 | iPad split panel |
| 2024-09-04 | Insight Generator, the first AI feature on the roadmap |
| 2024-09-18 | ★ Referral reward |
| 2024-10-04 / 10-18 | Share sheet on iOS / Android |
| 2024-10-11 | Restoring a cloud backup disabled by default; it now goes through support (v1.42.0) |
| 2025-02-07 | ★ Collaboration: free users can be invited to edit a whiteboard (the free seat) |
| 2025-05-16 | Can View / Can Edit permissions |
| 2025-06 → 08 | AI chat with selected context (cards, PDFs, whiteboards, images) |
| 2025-09-08 | Live public link (publishing) |
| ~2025-10 | ★ Heptabase Gallery; first product updates posted on Reddit (2025-10-23) |
| 2025-10-21 | Sync can no longer be deactivated (v1.75.8) |
| 2025-11-24 | Ask AI with the whole knowledge base as context |
| 2025-12-05 | ★ **Premium plan; free AI credits for every user; new tagline "Master anything you learn. Do your best research with AI."** |
| 2025-12 | Local auto-backups end ([help](https://support.heptabase.com/en/articles/11064116-how-does-auto-backup-work-in-heptabase)) |
| 2025-12-10 | Import `.docx` |
| 2025-12-11 | ★ Heptabase MCP |
| 2026-02-23 | Zotero integration |
| 2026-03-05 | ★ Premium+ plan; AI credits on Premium doubled |
| 2026-03-31 | AI Tutor |
| 2026-04-22 | ★ Heptabase CLI (for Claude Code and Codex) |
| 2026-05-04 | Mobile PDF highlights and annotations ("iOS & iPadOS only, Android coming soon") |
| 2026-07-24 / 07-27 | OpenRouter and open models; sign in with ChatGPT to use the plan's Codex credits |
| 2026-08-11 | ★ Community Letter & AMA: one "quality-focused month" every quarter |
| 2026-08-18 | AI agent and tutor on mobile |
| 2026-09-23 / 10-09 | ★ ChatGPT plugin / Claude plugin |
| 2026-10-27 | v1.114.0, the newest release |

**Order of platforms:** offline PWA (2021-06), then desktop for Mac and Windows (2021-10-12) and Linux nine days
later, then sync (2022-01), then the web app (2023-01), then capture-only mobile (2023-03), then full iOS and
Android on the same day (2023-08), then iPad layouts (2024). Electron is what let them ship three desktop
platforms in nine days. Android has full parity on paper but often gets features later (PDF annotation, 2026-05).
Where Google Play isn't available, support sends the APK on request; there is no public download link, to stop
look-alike pages ([help: APK](https://support.heptabase.com/en/articles/15410871-download-the-android-apk-safely)).

**Cadence** (I counted version headings on each yearly changelog page; 2022's page starts at v0.85.0 in
February):

| Year | Desktop/web releases | Mobile releases | Shipped-table rows | AI rows among them¹ |
|---|---|---|---|---|
| 2021 | (not on the changelog) | — | 170 | 0 |
| 2022 | ~140 | — | 143 | 0 |
| 2023 | 94 | 20 | 93 | 0 |
| 2024 | 107 | 44 | 44 | 4 |
| 2025 | 120 | 28 | 45 | 15 |
| 2026 (to 10-27) | 86 | 33 | 103 | 35 |

¹ Rows whose title matches `AI`, `Chat:`, `MCP`, `CLI`, `Plugin`, `Insight Generator` or `Transcript`: my own
keyword count.

So they release about two or three times a week, every week, for five years. In 2023 Alan said: "released over 400
versions in just 2 years … We also measure cohort-based retention, so we can see that users are much more
satisfied with the new versions" ([Reddit AMA](https://www.reddit.com/r/IAmA/comments/17colc2/i_am_alan_chan_cofounder_of_heptabase_a_visual/)).
The Shipped table got much thinner in 2024–2025 (44–45 rows a year against 93–170 before). The AMA put that down
to hiring and to collaboration work. The rows came back in 2026, and a third of them are AI.

### 1.3 Pricing and how it changed

| When | Plan | Source |
|---|---|---|
| Beta (archived 2022-06) | "Early-bird special pricing … If you have a hair-on-fire problem that requires early access". Monthly **$9.99** (list $11.99); yearly **$6.99/month = $83.88** (list $8.99). "Priority support in our Discord community"; "1-week money-back guarantee" | [Wayback 2022-06](https://web.archive.org/web/20220601000000/https://heptabase.com/) |
| 2023-08-31 (1.0) | Free 7-day trial; early-bird closed. Early birds "keep your discounted pricing forever" unless they ask for a refund | [help: early bird](https://support.heptabase.com/en/articles/10364311-what-s-early-bird-pricing-and-how-do-i-keep-it) |
| 2024 (archived 2024-06) | One plan: $11.99/month, or $8.99/month billed $107.88 yearly, "1 week free trial". The list included "Real-time syncing with local first support" | [Wayback 2024-06](https://web.archive.org/web/20240601000000/https://heptabase.com/) |
| 2025-02-07 | Free plan **only as an invited collaborator**: no journal, no personal whiteboards or card library, no tags, tasks, highlights or AI | [help: free plan](https://support.heptabase.com/en/articles/10519305-does-heptabase-offer-a-free-plan) |
| 2025-12-05 | Premium added; Pro subscribers and trial users get monthly Gemini credits ("we're collaborating with Google to give all Pro subscribers and free trial users a monthly AI credit") | [Reddit, v1.81.0](https://www.reddit.com/r/heptabase/comments/1pehhn5/heptabase_v1810_update_free_ai_usage_for_all_users/) |
| 2026-03-05 | Premium+ added | [changelog 2026](https://wiki.heptabase.com/changelog/changelog) |
| Today | **Pro** $11.99/month or $107.88/year: unlimited notes and collaborators, 100 AI credits/month on Gemini only. **Premium** $23.99 or $215.88: unlimited PDF uploads and parsing, free unlimited Q&A on basic models, GPT/Claude/Gemini, AI Tutor, 1,800 credits. **Premium+** $71.99 or $647.88: 8,100 credits, 33% cheaper per credit. Early-bird Pro stays $9.99 or $83.88. Credits don't roll over. On-demand usage has a monthly cap. Bring your own OpenAI or Anthropic key (the agent only, not the Tutor) or sign in with ChatGPT/Codex | [pricing](https://heptabase.com/pricing), [help: plans](https://support.heptabase.com/en/articles/12990121-plans-and-pricing) |

Policies around the price:
- **When you stop paying:** "You can still access and export all your content in Heptabase indefinitely. However,
  you'll need to renew your subscription to create new notes or edit existing ones"
  ([help](https://support.heptabase.com/en/articles/10364273-what-happens-to-my-notes-after-my-subscription-or-free-trial-ends)).
- **No lifetime deal:** "No at the moment" ([AMA 2024-11](https://wiki.heptabase.com/ama-2024-11)).
- **No education, nonprofit or NGO discount:** "We'll revisit these options once we've expanded our customer
  support capacity"
  ([help](https://support.heptabase.com/en/articles/10364945-does-heptabase-offer-an-educational-nonprofit-ngo-or-npo-discount)).
- **No regional pricing.** Asked about in 2023 ("12 USD/month is beyond my spending capacity" from India, Ukraine
  too); answered "Yes, we will consider doing that"
  ([Reddit AMA](https://www.reddit.com/r/IAmA/comments/17colc2/i_am_alan_chan_cofounder_of_heptabase_a_visual/)).
  The Help Center lists nothing like it today.
- **Refunds:** the latest charge in full, if you haven't used the app or AI in that period; otherwise case by case
  ([help](https://support.heptabase.com/en/articles/10364254-how-do-i-request-a-refund)).
- **The trial can't start on mobile.** You start it on the web; mobile sign-in works only for an email that has
  started a trial or subscribed
  ([help](https://support.heptabase.com/en/articles/12318769-why-can-t-i-start-a-free-trial-on-the-mobile-app)).
  `[INFERENCE: this keeps every payment off the App Store and Play billing]`
- **Affiliates** get a 20% lifetime commission; there's no discount for the referred user
  ([help](https://support.heptabase.com/en/articles/10733047-affiliate-program-q-a)). A separate in-app referral
  reward exists since 2024-09-18 ([video](https://www.youtube.com/watch?v=JkdFAinFa68)).
- **No ads:** "It doesn't have ads … Subscriptions"
  ([Reddit AMA](https://www.reddit.com/r/IAmA/comments/17colc2/i_am_alan_chan_cofounder_of_heptabase_a_visual/)).

### 1.4 Data: local, sync, encryption, backups, ownership

| Aspect | What Heptabase does or says | Source |
|---|---|---|
| Origin | "The v1 of Heptabase was a pure local tool" | [2022 Recap](https://medium.com/heptabase/to-heptabase-users-2022-recap-82b1e188ef8c) |
| Offline-first | "Since the closed alpha stage, Heptabase has been an offline-first desktop application"; real-time sync "while retaining full offline support" | [1.0](https://wiki.heptabase.com/version-one), [Recap](https://medium.com/heptabase/to-heptabase-users-2022-recap-82b1e188ef8c) |
| Where the data is | "The desktop app stores data in a local database for offline use. When cloud sync is enabled, data is also stored on Heptabase's cloud infrastructure, including Amazon Web Services", us-west-1. The web app keeps a local copy in the browser's storage; the first web app loaded every note at once | [help: is my data safe](https://support.heptabase.com/en/articles/10448141-is-my-data-safe-in-heptabase), [help: storage full](https://support.heptabase.com/en/articles/10410165-what-does-your-local-storage-is-almost-full-mean), [Recap](https://medium.com/heptabase/to-heptabase-users-2022-recap-82b1e188ef8c) |
| Encryption | AES-256 at rest (managed by AWS), TLS in transit. "Encryption in transit and server-side encryption at rest are different from end-to-end encryption. Cloud features such as search and AI need to process readable content on servers." Search runs on Elastic Cloud; AI search on Turbopuffer, with chunks, titles and vectors | [help: is my data safe](https://support.heptabase.com/en/articles/10448141-is-my-data-safe-in-heptabase) |
| End-to-end encryption | Not offered. "App: End-to-End encryption for chosen cards" is at Nextup Priority 2. A 2023 question ("If I hate cookies and tracking and love end to end encryption, will Heptabase ever be for me?") went unanswered | [Nextup](https://wiki.heptabase.com/roadmap/nextup), [Reddit AMA](https://www.reddit.com/r/IAmA/comments/17colc2/i_am_alan_chan_cofounder_of_heptabase_a_visual/) |
| Sync switch | 2025-04-03: the button moved to Advanced "to prevent misuse". 2025-10-21: "We no longer support deactivating cloud sync." Reason: "Switching sync is prone to data errors in the current Heptabase architecture" | [changelog 2025](https://wiki.heptabase.com/changelog/2025), [help](https://support.heptabase.com/en/articles/12625706-why-are-the-cloud-sync-buttons-missing) |
| Backups | 2021: automatic local `All-Data.json`. 2024-10-11: restoring a cloud backup disabled by default; restores now go through support. 2025-12: "we'll no longer offer auto-local backups", and cloud backups "don't include attachments". Manual "Export now" (Markdown plus `All-Data.json`), weekly or monthly recommended. "Restoring data yourself may cause issues if your backup files and current data have different schema versions" | [help: auto-backup](https://support.heptabase.com/en/articles/11064116-how-does-auto-backup-work-in-heptabase), [help: restore](https://support.heptabase.com/en/articles/10441710-how-to-restore-data-from-cloud-backup-files) |
| History | Version history per card (2023-09) and per whiteboard (2024-01). A Git-like snapshot of a whole whiteboard: "I don't think this is coming in the near future considering how engineering-heavy it is" | [roadmap](https://wiki.heptabase.com/roadmap), [Letter](https://www.reddit.com/r/heptabase/comments/1vliyvi/heptabase_community_letter_ama/) |
| Export | Markdown export since 2021, and named as a promise in 1.0: "Any content written in the card editor can be exported as Markdown files at any time". PDF (2024), CSV/Excel for tag databases (2026-08), whiteboard as image (2026-04). "The receiving app may not preserve Heptabase's whiteboard layouts, relationships, or metadata" | [1.0](https://wiki.heptabase.com/version-one), [help: sustainability](https://support.heptabase.com/en/articles/10364279-business-sustainability-and-data-portability) |
| Shutdown pledge | "If Heptabase's company were to shut down one day, we would open-source Heptabase and maintain it together with the user community" | same |
| Account deletion | Support turns on a Delete Account button, then the user deletes. Backups are deleted immediately; there's no grace period | [help](https://support.heptabase.com/en/articles/10563422-how-do-i-permanently-delete-my-account) |
| AI and privacy | "You should be able to decide what data you want to send to those AI models" (2024-08). Since 2025-12: "self-hosting all data parsing and embedding services". Space search "is not a master switch"; there are no exclusions per card or per whiteboard. A bring-your-own key "does not make the workflow local-only" | [AMA 2024-08](https://wiki.heptabase.com/ama-2024-08), [v1.81.0 post](https://www.reddit.com/r/heptabase/comments/1pehhn5/heptabase_v1810_update_free_ai_usage_for_all_users/), [help: AI access](https://support.heptabase.com/en/articles/13009956-what-space-content-can-the-ai-agent-access) |
| API | 2024-08: APIs "won't happen this year, and probably not next year … releasing APIs too soon could lead to frequent breaking changes … and expose more attack surfaces". Shipped in their place: MCP (2025-12), a CLI that drives the running desktop app (2026-04), and ChatGPT and Claude plugins (2026-09/10). "Internal endpoints and direct access to app databases are not supported" | [AMA 2024-08](https://wiki.heptabase.com/ama-2024-08), [help: API](https://support.heptabase.com/en/articles/10447604-does-heptabase-provide-a-public-api) |

**How sync went, from the changelog.** I counted lines that mention sync: 21 (2022), 15 (2023), 25 (2024), 20
(2025), 26 (2026). Lines about sync fixes or stability: 6, 13, 25, 18, 11. The 2026 page also has 12 notices of
the form "Migrate the data schema … Please update your Heptabase desktop and mobile apps … and refresh your web
app to sync." Named events:
- "Our cloud sync was not perfect. Syncing could have conflict. … After three months of rebuilding our backend …
  real-time" (2022-10) ([Recap](https://medium.com/heptabase/to-heptabase-users-2022-recap-82b1e188ef8c)).
- "Introduces a mechanism for handling sync conflicts" (2023-11) ([changelog 2023](https://wiki.heptabase.com/changelog/2023)).
- "the sync status light would be green even when offline" (2023-06, fixed) (same).
- "Fixed a sync issue that caused data inconsistency across devices" (2025-04)
  ([changelog 2025](https://wiki.heptabase.com/changelog/2025)).
- From the data-loss guide: "one device may have encountered a sync issue and mistakenly reported that the data
  was synced. … Log in to the web app to see if your data matches"
  ([help: lost data](https://support.heptabase.com/en/articles/10575224-i-ve-lost-my-data-how-can-i-recover-it)).
- Bulk imports from Obsidian, Notion or Readwise "might stall the syncing process"
  ([help: unsynced](https://support.heptabase.com/en/articles/10575619-troubleshoot-unsynced-desktop-changes)).
- "Making Heptabase collaborative and offline-first at the same time introduces a huge amount of technical
  problems … we need to have an engineer fully dedicated to it" (2024-11)
  ([AMA 2024-11](https://wiki.heptabase.com/ama-2024-11)).

### 1.5 Import

From the [help article](https://support.heptabase.com/en/articles/10447948-import-notes-from-other-apps):
- **Generic import:** `.md`, `.txt` and `.docx`.
- **Notion (beta):** "only … partial contents (mainly pages)", from Notion's "Markdown & CSV" export with subpages.
- **Obsidian:** the vault as a `.zip`, or files one by one. "All identifiable wikilink and markdown link … will be
  converted to standard markdown link"; "All inline tags will be imported to Heptabase's tag system";
  attachments are uploaded.
- **Roam and Logseq (beta):** "only … journals and pages. We do not support importing block level references".

Order: single files (2021-08) → a Markdown vault (2022-05) → named importers (2023-11) → docx (2025-12). Import
moves into Heptabase's database and rewrites links. Nothing is kept in place.

### 1.6 How they communicate

- **Public wiki** ([wiki.heptabase.com](https://wiki.heptabase.com/), Docusaurus) holds the guides, the dated
  "Vision" essays (2020-06 → 2023-08), the AMA record, the roadmap and the changelog in one place. The site
  footer links Changelog, Roadmap, Wiki and Pricing next to each other ([home](https://heptabase.com/)).
- **Roadmap layout** ([roadmap](https://wiki.heptabase.com/roadmap)):
  - "Last updated on 2026/10/27".
  - **Working**: five items.
  - **Done (internal testing, not yet shipped)**: one item.
  - **Upcoming → Nextup**, split into Priority 1/2/3 and Backlog, with its own date.
  - **Shipped**: one row per feature, with *Name (linked to a 30–90 s YouTube demo) | Date | Version*.
- **Nextup across time** (Wayback snapshots):

  | Item | First seen | Status 2026-10 |
  |---|---|---|
  | Multiple workspaces / spaces | P1 by 2024-03 | **P2**, not shipped |
  | Handwriting | P1 by 2025-01 | P1, not shipped. "Handwriting is a mobile-first feature, while Heptabase is built with web technology" ([Letter](https://www.reddit.com/r/heptabase/comments/1vliyvi/heptabase_community_letter_ama/)) |
  | Spaced repetition | Announced for 2023 ([Recap](https://medium.com/heptabase/to-heptabase-users-2022-recap-82b1e188ef8c)); P3 in 2025-01 | P1, not shipped |
  | Publishing | P1 by 2024-07 | Live public link shipped 2025-09; "Blog publishing" at P3 |
  | Readwise v3, Live query, Global undo | P2/P3 since 2023–24 | Still P3 |

- **Changelog:** one page per year, every version dated, short user-facing lines, bug fixes listed with
  everything else ([changelog](https://wiki.heptabase.com/changelog)). Roughly every 4–8 weeks there's an
  announcement post on Reddit and Discord, signed by Alan.
- **Letters and AMAs:** a yearly recap (2022), long launch essays (1.0), AMAs on Discord written up on the wiki
  (2024-08, 2024-11), a Reddit AMA in r/IAmA (2023-10), and a Community Letter with an AMA on r/heptabase
  (2026-08). They didn't post updates on Reddit until 2025-10: "We only recently realized that this Reddit
  community is (semi)active"
  ([Reddit](https://www.reddit.com/r/heptabase/comments/1oe3spo/heptabase_september_update/)).
- **Openly opinionated about scope:** "we make it clear both internally and externally that Heptabase is a tool for
  making sense of complex topics, and we won't build anything that's not helpful for this purpose"
  ([Reddit AMA](https://www.reddit.com/r/IAmA/comments/17colc2/i_am_alan_chan_cofounder_of_heptabase_a_visual/)).
  Asked for calendar integration and time tracking, Alan replied that "you should check out more specialized
  tools like Tackle instead of wishing that Heptabase would support it one day"
  ([AMA 2024-08](https://wiki.heptabase.com/ama-2024-08)).

### 1.7 Community

- **Discord:** "almost 7k members" in 2023-01
  ([Recap](https://medium.com/heptabase/to-heptabase-users-2022-recap-82b1e188ef8c)); **18,295** members with 1,118
  online on 2026-10-28 (Discord's invite API). "About 10% of users participate in Discord"
  ([help: feedback](https://support.heptabase.com/en/articles/10442002-where-to-share-feedback)).
- **r/heptabase:** small. 152 posts in five years; 66 of them in 2026, most of those Alan's update posts (archive
  count).
- **Gallery** (~2025-10): "a curated collection of whiteboards". Submissions are reviewed on a rolling basis;
  Alan's own course and book notes are in it ([Gallery](https://heptabase.com/gallery),
  [Reddit](https://www.reddit.com/r/heptabase/comments/1oe3spo/heptabase_september_update/)). Its first comment
  reported a broken gallery link.
- **Creators:** the affiliate program was "to support and motivate our creators". Tom Solid's Paperless Movement
  is the creator users keep pointing to
  ([Reddit](https://www.reddit.com/r/heptabase/comments/1ip2vad/longtime_notion_user/)).
- **Users as research:** "My designer and I conduct all the UI/UX research … face-to-face interviews … into
  jobs-to-be-done … low-fidelity mockups … user testing"
  ([Reddit AMA](https://www.reddit.com/r/IAmA/comments/17colc2/i_am_alan_chan_cofounder_of_heptabase_a_visual/)).
  Users with a request are invited to "schedule a user interview" with the designer
  ([AMA 2024-11](https://wiki.heptabase.com/ama-2024-11)). In early 2024 they ran a poll on 27 usability
  features, and "the majority of features that received > 150 votes have been shipped" (same).
- **Hiring:** "We hired all employees from our user base" (2023).
- **Supporting research:** "We're a sponsor of Andy Matuschak"
  ([Recap](https://medium.com/heptabase/to-heptabase-users-2022-recap-82b1e188ef8c)).

### 1.8 Support

- **Channels:** in-app (Intercom, since v1.8.0, 2023-09) and email, "both reach the same support inbox". "We read
  and respond to every message ourselves … Monday to Friday, 9:00 AM to 6:00 PM London time … within 24 hours"
  ([help: contact](https://support.heptabase.com/en/articles/10448156-how-do-i-contact-heptabase-support)).
- **Discord vs in-app:** Discord for casual talk; in-app for bugs and requests, because "Bug reports become
  individual tickets … receive notifications within Heptabase once issues are resolved"
  ([help: feedback](https://support.heptabase.com/en/articles/10442002-where-to-share-feedback)). In public, Alan
  keeps sending people to in-app support "so it gets a higher priority, and we'll notify you when we ship them"
  ([Letter](https://www.reddit.com/r/heptabase/comments/1vliyvi/heptabase_community_letter_ama/)).
- **Templates** for bug reports, billing questions and feature requests, written to be pasted into "your AI
  assistant". Feature requests start from "The problem I'm trying to solve", and the guide asks for "one request
  per conversation" ([help](https://support.heptabase.com/en/articles/15310218-get-the-best-help-from-heptabase-support)).
- **Data loss** has its own report path ("Report a bug → ❗ Data loss"), and the guide says to preserve first: "Do
  not reinstall the app, reload data from the cloud, or overwrite data until you have preserved the content"
  ([help](https://support.heptabase.com/en/articles/10575224-i-ve-lost-my-data-how-can-i-recover-it)).
- **Many actions are support-gated:** restoring a cloud backup, turning sync back on, deleting an account,
  getting the Android APK, and moving the attachment folder.
- **Support capacity is the stated limit:** "at the current scale, 0.1% of the customer base is still quite large
  … otherwise it will exceed our customer support capacity"
  ([AMA 2024-11](https://wiki.heptabase.com/ama-2024-11)). Discounts are deferred for the same reason (§1.3).
  2026-08: "Ethan (our designer) and I will directly handle in-app support every day"
  ([Letter](https://www.reddit.com/r/heptabase/comments/1vliyvi/heptabase_community_letter_ama/)).

### 1.9 What users complain about (AMA, Reddit)

| Complaint | Evidence (dated) | Their answer |
|---|---|---|
| **Price, no regional pricing** | Most-upvoted question in the 2023 AMA (33 points): India and Ukraine; "Scrintal … do have regional pricing" | "We will consider" (2023); nothing since |
| **No free plan; 7 days is too short to try a knowledge base** | "If I don't like it I have to pain-stakingly migrate all notes" ([2024-04](https://www.reddit.com/r/heptabase/comments/1c1gj8b/pricing/)); one user made a throwaway account for the trial | Free collaborator seat (2025-02) |
| **Privacy: no E2EE, no local-only mode, a web stack** | "I am NOT uploading my personal or project data anywhere … There's no iCloud integration" ([2024-07](https://www.reddit.com/r/heptabase/comments/1e3wf8w/i_really_want_to_like_heptabase_but/)); the E2EE question in the 2023 AMA | E2EE for chosen cards at P2 (2026); sync can't be turned off (2025-10) |
| **Export loses the work** | "The whole point is the visual representation … If that ends up as 100,000 small individual documents" ([2024-08](https://www.reddit.com/r/heptabase/comments/1etpxv1/mapstructure_in_a_postheptabase_aera/)); "Their heptabase backup is automated, but its in .json format … They should have both … Markdown export/backup automated" ([2024-12](https://www.reddit.com/r/heptabase/comments/1hj0m55/heptabase_longevity_and_community/)); "Markdown export produces empty md files" ([2026-03](https://www.reddit.com/r/heptabase/comments/1rtgfev/)) | The shutdown pledge; whiteboard-as-image (2026-04); export fixes in every year's changelog |
| **Performance: large whiteboards, iPad** | "almost unusable on ipad … freezes … 5-10 seconds" ([2026-02](https://www.reddit.com/r/heptabase/comments/1r9okuj/app_is_slow_on_mac_and_almost_unusable_on_ipad/)); "almost unusable once I have a robust whiteboard" (Letter, 2026-08) | 2026-10-16: "significantly improved large whiteboard performance" ([Reddit](https://www.reddit.com/r/heptabase/comments/1x7ezsz/weve_significantly_improved_large_whiteboard/)) |
| **Mobile lags behind** | 2023 AMA ("Not sure I would call it full featured"); 2026-08: "It's just a clunky capture tool" | Mobile parity work in 2026 (26 mobile rows shipped this year) |
| **Items that never leave the roadmap** | Handwriting: "I saw it in the priority list about two years ago and subscribed"; multiple spaces: "Last year I switched … to Capacities … I've seen multiple spaces on the roadmap for quite sometime" ([2026-03](https://www.reddit.com/r/heptabase/comments/1rxvkej/multiple_spaces/)) | Explanations (web stack, complexity) |
| **AI before basics (2025 →)** | "The biggest issue for me is the chase for AI. There is a lot of important fixes on the roadmap that have been pushed down" (PhD student who left, [2025-10](https://www.reddit.com/r/heptabase/comments/1nvysr9/what_are_good_and_bad_things_about_heptabase_in/)); "Less AI and more basic features" ([2026-08](https://www.reddit.com/r/heptabase/comments/1vg394b/less_ai_and_more_basic_features_especially_for/)) | The Letter: "Looking back, there are several product decisions I would make differently"; a quality month every quarter; AI buttons you can switch off |
| **AI credits are confusing and cause anxiety** | One journal edit "consumed around 700 AI credits" ([2026-08](https://www.reddit.com/r/heptabase/comments/1vjv53c/the_problems_ive_been_experiencing_with_heptabase_ai/)); a Pro user thought they couldn't use their own key because the pricing page says "Gemini only" ([2026-08](https://www.reddit.com/r/heptabase/comments/1vrml15/heptabase_update_mobile_ai_agent_tutor_upcoming/)) | OpenRouter, ChatGPT sign-in, a cheaper harness |
| **AI can't be scoped** | "We need a feature that can exclude cards or whiteboards from search when querying the AI" ([2025-12](https://www.reddit.com/r/heptabase/comments/1pehhn5/heptabase_v1810_update_free_ai_usage_for_all_users/)); work and personal notes mixed | "Have you tried telling AI 'don't search my notes'"; multiple spaces at P2 |
| **Walled garden, no API** | "Currently Heptabase is like a walled garden" ([AMA 2024-08](https://wiki.heptabase.com/ama-2024-08)) | MCP and CLI (2025-12 / 2026-04) |
| **Shipping got slower** | "I really need a new version on the roadmap. Do you consider extending your team" ([AMA 2024-11](https://wiki.heptabase.com/ama-2024-11)) | "The short answer is no"; hiring had slowed shipping |
| **Longevity** | "Do you guys ever concern about Heptabase longevity? … niche app … community is pretty small" ([2024-12](https://www.reddit.com/r/heptabase/comments/1hj0m55/heptabase_longevity_and_community/)); "A critical reason I have committed … was your claim that you were funded for ~10yrs" (Letter) | Profitability and the open-source pledge |

---

## 2. Why (their reasoning)

- **Charge from day one, stay small, stay profitable.** It keeps control and trust: "a small team that has full
  control of the company's direction" ([AMA 2024-08](https://wiki.heptabase.com/ama-2024-08)). "We believe that a
  sound financial situation will allow users to use Heptabase more confidently, without having to worry that poor
  company operations will force them to relocate the notes"
  ([1.0](https://wiki.heptabase.com/version-one)). They raise money only to be useful, and "always try not to raise
  too much, so I can maintain better control" (2023 AMA).
- **A narrow, opinionated product.** "We're not trying to build the best PKM product." The design is "optimized
  for an opinionated workflow … people who like it stick with it and find Heptabase 10x better … while people who
  don't like it will go on to use other PKM products" ([AMA 2024-08](https://wiki.heptabase.com/ama-2024-08)).
  Saying no is the strategy: "People request thousands of features, and we need to have clear guidelines on 'what
  not to build'" (2023 AMA).
- **Ship often, measured by retention.** "If you can make a quantum of improvements every day, your product will
  become really good in a relatively short amount of time." They cite Paul Graham's startup lessons (2023 AMA).
  Development "is guided by two things: … how far we are from our vision … [and] what our current retention
  number is" (same).
- **Usability is prioritised by in-app requests; capability by the vision.** "Regarding usability-driven
  features, we prioritize based on the requests we receive through our in-app support" (2024-08). Even "basic"
  asks get weighed by who needs them: "my mom is a Heptabase user and I don't think she will ever need any of
  these features" (same).
- **No API yet, to protect the pace of change** (§1.4). They chose MCP and the CLI when agents became the
  consumers.
- **The AI pivot.** "When I tried GPT-5, I was blown away … I decided that for Heptabase to accomplish its mission,
  we needed to refocus our company to build the product with AI at its core, not just as a feature"
  ([Letter](https://www.reddit.com/r/heptabase/comments/1vliyvi/heptabase_community_letter_ama/)). Credit tiers
  follow from "AI usage has a real cost" (same).
- **Giving up local controls.** Their architecture couldn't make switching sync on and off safe (§1.4).
  Self-restore is gated because of schema-version mismatches
  ([help](https://support.heptabase.com/en/articles/10441710-how-to-restore-data-from-cloud-backup-files)).
  `[INFERENCE: one server-held model makes collaboration, server search, AI indexing, the web app and support
  simpler; each local escape hatch was a source of bugs and tickets, so they removed them]`
- **Support channel design.** In-app support gives tickets, version details and private conversations; Discord
  reaches only ~10% of users ([help: feedback](https://support.heptabase.com/en/articles/10442002-where-to-share-feedback)).

---

## 3. Lessons for pile

Verdicts: **Adopt** (take as is) · **Adapt** (take, changed for pile's model) · **Avoid** (and why) ·
**Already have** (with the cite).

### 3.1 Pricing and money

| # | Heptabase idea | Verdict | For pile, concretely |
|---|---|---|---|
| P1 | Charge exactly when you start running servers (Stripe in the same release as sync, 2022-01-09) | **Already have** (as the plan) | `docs/research/sync-offering.md:89-91` already says to charge for hosted pile Sync and paid setup, never for the app. Heptabase's history backs that: what they charged for from day one was the cost they had to run. |
| P2 | **Early-bird price kept forever** (grandfathered since 2022, restored after a later downgrade) | **Adopt** | When hosted pile Sync launches, the first subscribers keep their price for as long as they stay subscribed, written in the sign-up terms. It costs little at $0.10–0.81 a user a month (`sync-offering.md:34-35`) and answers the "longevity" worry with something concrete. Add it to `sync-offering.md` §2.2. |
| P3 | "Read and export everything indefinitely" after the subscription ends | **Adapt** | pile's version is stronger: every device keeps the whole pile (`sync-offering.md:40`), so stopping payment never locks a page. What's missing is a written promise for the hosted bucket: how long after a lapse it stays readable, and that one command copies it to the user's own R2. Add it to `sync-offering.md` §3.1's "one sentence each". |
| P4 | No free tier; 7-day trial; a free seat only through an inviting payer | **Avoid** | The app and bring-your-own sync are free (`sync-offering.md:89-91`). A trial clock on a journal punishes the "try it for a month" use; Heptabase's users complain about exactly that (§1.9). |
| P5 | No regional pricing; Discount requests deferred for support reasons | **Adapt** | For hosted pile Sync, the free bring-your-own-Cloudflare path *is* the regional option, but R2 asks for a card (`sync-offering.md:111-115`) that some countries can't easily provide `[INFERENCE]`. If hosted sync is cheap ($48/year, `sync-offering.md:34-35`), a regional price through Stripe is a few hours of work. Decide before launch, not after the first "beyond my spending capacity" post. |
| P6 | AI as credit tiers (Pro Gemini-only, Premium, Premium+, on-demand, credits that expire) | **Avoid** | It made users feel AI work came at the expense of non-AI work ("prioritizing Premium users over Pro users", Letter), and it confused people (the bring-your-own-key misunderstanding, the 700-credit edit). pile already has the user bring the model: OpenRouter with zero retention and a key in the Keychain (`docs/PLAN-roadmap.md:259`), plus subscription sign-ins (`docs/research/agent-subscriptions.md:34`). Never resell model usage. What to take: show the cost of a thread in the thread (tokens and dollars from OpenRouter's response), so nobody is anxious about a run. |
| P7 | The trial can't start on mobile (payment kept out of the app stores) | **Adapt** | Sell hosted pile Sync on pile.quest and the Mac only; the iPhone joins an existing connection, as it already does through a link from the Mac (`docs/PLAN-sync.md:423-427`). `[INFERENCE: Apple's rules on in-app purchase for a service sold elsewhere need checking before launch]` |
| P8 | Affiliates at 20% lifetime; in-app referral rewards | **Avoid (for now)** | Nothing to sell yet; it's a support and accounting cost for one person. Revisit only if hosted sync grows by word of mouth. |
| P9 | Profitability and a small team presented to users as a reason to trust | **Adapt** | pile's equivalent costs nothing: open source (Apache-2.0, `Cargo.toml:11`) plus plain files (`docs/PLAN-roadmap.md:44-46`) answers "what if you vanish?" better than Heptabase's pledge to open-source the app if they shut down. Say it in one line on pile.quest and in the import screen's summary. |

### 3.2 Roadmap and changelog communication

| # | Heptabase idea | Verdict | For pile, concretely |
|---|---|---|---|
| R1 | A public roadmap page: *Working / Done (testing) / Nextup P1–P3 / Backlog / Shipped (date, version, demo video)*, stamped "Last updated" | **Adapt** | pile's `docs/PLAN-roadmap.md` already has Status (`:70-87`), a Backlog by outcome (`:89-158`) and "Not now" (`:279-288`), but it's written for Sahil and agents. Publish a short page on pile.quest made from it: *Working* (today: sync on the iPhone, pile-editor E5), *Next* (≤ 5 items, each with the date it entered), *Not now* (with "comes back when"), *Shipped* (date, version or commit, a 20–40 s clip). Keep the Status table as the source of truth. |
| R2 | P1 items that sit for years (spaces, handwriting, spaced repetition) | **Avoid** | Users quote these when they leave (§1.9). Rule for the public page: an item in *Next* for more than one quarter either ships, moves to *Not now* with the reason, or gets a dated note. pile's "Not now / Comes back" column (`docs/PLAN-roadmap.md:281-288`) is the right shape; the public page needs the date an item entered. |
| R3 | A changelog with every version dated, short user-facing lines, fixes included | **Adopt** | `scripts/release.sh` already gates every release on tests and benchmarks (`docs/PLAN-roadmap.md:153-158`); have it require a dated `CHANGELOG.md` entry (user-facing lines, fixes included) and reuse that text as the TestFlight notes. |
| R4 | Visible schema-migration notices ("update all your apps … refresh your web app to sync") | **Adapt** | pile's log formats will change too (log v2, `docs/PLAN-sync.md:8-10`). Whenever a release changes what's written to the bucket, the changelog line and the app say which older versions stop syncing, as Heptabase does. Don't copy their frequency: 12 such notices in 2026 is a sign of churn. |
| R5 | Letters and AMAs, archived on the wiki, with the founder taking responsibility for mistakes | **Adopt** | A short letter every quarter or half-year in `docs/` and on the site: what shipped, what slipped and why, what's next. The 2026-08 Letter rebuilt trust by naming the three complaints and committing to a cadence. pile's equivalent material already exists in the backlog's "Done" notes (`docs/PLAN-roadmap.md:99-109`). |
| R6 | One "quality-focused month" every quarter | **Adapt** | For one person, a fixed **fix week** after each feature milestone, driven by `agent/feedback.md` (`docs/PLAN-roadmap.md:91-93`) and, later, outside reports. Say it publicly so users know the basics have a slot. |

### 3.3 Community

| # | Heptabase idea | Verdict | For pile, concretely |
|---|---|---|---|
| C1 | **Gallery** of real whiteboards, curated, with the founder's own included | **Adapt** | pile's equivalent of a whiteboard is a *behaviour someone set up*: a skill, a view, a day-page routine ("people build with their agent", `docs/PLAN-roadmap.md:28-40`). A curated gallery of `agent/skills/*` folders and day-page setups, each with a screenshot and one paragraph, installable by copying files. Start with Sahil's own (carry tasks, monthly review) when skills land (`docs/PLAN-roadmap.md:236`). Skills are code, so curate and review them: Heptabase's whiteboards are inert, pile's skills can run. |
| C2 | Discord as the main venue (18k members, ~10% of users), Reddit adopted late | **Adapt** | One venue, chosen on purpose: GitHub Discussions fits an open-source repo and is searchable; Discord takes daily moderation `[INFERENCE]`. Either way, bugs go to a tracked channel (C4), not chat. |
| C3 | Hire from users; interview users about jobs-to-be-done; feature polls | **Adopt** (interviews) | The paid setup calls (`sync-offering.md:246-256`) double as user interviews: note where each person gets stuck, as that section already suggests. A poll is worth it only once there are more than a few dozen users. |
| C4 | Requests start from "The problem I'm trying to solve"; one per conversation; a template ready for "your AI assistant" | **Adopt** | pile's Help menu gets a **Report a problem** / **Suggest something** item that fills in the version, macOS/iOS, sync status and the template, and opens a GitHub issue or an email. The pile skill compiled into the app (`docs/PLAN-roadmap.md:126-127`) can draft it from a thread. |
| C5 | Creators and affiliates (Tom Solid) do the teaching | **Avoid (for now)** | Not until there's something to sell (P8). |

### 3.4 Data ownership, local-first, backups, encryption

| # | Heptabase idea | Verdict | For pile, concretely |
|---|---|---|---|
| D1 | Local-first walked back: no sync-off switch, no local backups, restore through support | **Avoid** | This is the clearest warning in the whole review. The lesson isn't "Heptabase is bad". It's that these escape hatches get removed when the architecture can't keep them safe. pile's must stay *safe by construction*: snapshots to a folder (built, `docs/PLAN-roadmap.md:76`), sync that can be left (Disconnect, `:120`), and history that is files. Write it as a guarantee in `docs/PLAN-guarantees.md`: "sync can always be turned off and on without data loss; local snapshots are never removed as a feature". Then test it, the way Heptabase couldn't. |
| D2 | Recovery and restore only through support, because of schema-version risk | **Already have** (better) | The recovery kit restores every page from 24 words, self-served, tested end to end (`docs/PLAN-sync.md:552-597`). Keep it self-service; never require support. |
| D3 | Encrypted at rest and in transit only; E2EE "for chosen cards" deferred | **Already have** (better) | pile encrypts on the device, with keyed names (`sync-offering.md:82-84`). Heptabase's help page says what E2EE costs: server search, AI search, the web app and collaboration all need readable content. pile gives those up; say so plainly on the site. Shares are already rendered on the Mac (`docs/PLAN-roadmap.md:171-173`). |
| D4 | The data-loss guide: "Do not reinstall … reload … overwrite until you have preserved the content"; "a device … mistakenly reported that the data was synced" | **Adopt** (the guide) + **Already have** (honest status) | Write `docs/help/lost-something.md` (or an in-app Help page) in the same order: page history (⌘⇧H), snapshots, the recovery words, and what not to do. pile's sync status already shows what it couldn't do (`docs/PLAN-roadmap.md:118-119`). Never show "synced" from a device that hasn't confirmed its last upload. |
| D5 | Markdown export that loses layout and metadata; automatic backups in JSON | **Already have** | pile's files *are* the export (`docs/PLAN-roadmap.md:44-46`); stems are files and links are standard Markdown (`docs/research/import-obsidian.md:52-53`). The one Heptabase-style risk is pile-only metadata in `.pile/` (thread places, `docs/research/sync-offering.md:17`): keep it optional, so pages read correctly without it. |
| D6 | Shutdown pledge: "we would open-source Heptabase" | **Already have** | pile is open source now (`Cargo.toml:11`). |
| D7 | AI scope: users want to exclude whiteboards or cards; "Space search … is not a master switch" | **Adapt** | pile's agent already has a deny list and scope (`docs/PLAN-roadmap.md:129-132`). Add a user-set exclusion, a `.pileignore`-style list or `agent: never` frontmatter, enforced by the tools and not the prompt, so "never send my therapy notes" is a guarantee. Heptabase only has a prompt instruction. (The agent slice may cover this in more depth.) |

### 3.5 Sync

| # | Heptabase idea | Verdict | For pile, concretely |
|---|---|---|---|
| S1 | Offline-first sync rebuilt twice, conflict handling added a year later, stability fixes every year | **Already have** (the right base) | pile chose an operation log with Eg-walker, oracles and a slow reference (`docs/PLAN-sync.md:53-55`), never last-writer-wins (`:47`). Heptabase's record is the evidence for spending the testing effort up front (`docs/PLAN-guarantees.md`). Expect sync to stay permanent work and budget for it. |
| S2 | Collaboration on top of offline-first took an engineer full time | **Avoid (now)** | pile's sync plan rules out live co-editing (`docs/PLAN-sync.md:24-25`). Keep it out until one person's sync is boring. |
| S3 | Bulk imports stall sync | **Adapt** | The first sync after an Obsidian import uploads everything and the lock keeps it (`docs/research/import-obsidian.md:36-39`). Upload in paced chunks with visible progress, and let the import screen leave folders out, as that doc already suggests. |
| S4 | Migrations that make older apps stop syncing | **Adapt** | See R4: version the bucket format, refuse cleanly, and say which versions in the changelog. |

### 3.6 Import

| # | Heptabase idea | Verdict | For pile, concretely |
|---|---|---|---|
| I1 | Generic Markdown first (2021–22), named importers later, marked **beta**, each with export steps for the other app | **Adopt** (labels and per-app steps) | `docs/research/import-obsidian.md:40-42` plans Obsidian first, others later. Copy the help-page shape for each source (how to export from Notion, "Markdown & CSV", include subpages) and label each importer beta until it's been run on a real vault. |
| I2 | Imports convert: wikilinks rewritten, inline tags to the tag system, content moved into their database | **Avoid** | pile copies bytes and reads wiki links as they are (`docs/research/import-obsidian.md:14-17`, `:30-35`), keeping the vault reusable. That's a selling point; Heptabase's import is one-way. |
| I3 | Roam/Logseq: "journals and pages", no block references | **Adapt** | Logseq's and Roam's journals map straight onto pile's day pages (`days/YYYY-MM-DD.md`, `import-obsidian.md:50`), the best fit after Obsidian and Day One. Mention block references as a known loss in the import report. |

### 3.7 Platforms

| # | Heptabase idea | Verdict | For pile, concretely |
|---|---|---|---|
| L1 | Electron bought three desktop platforms in nine days and a web app; it cost handwriting, iPad and whiteboard performance, and Windows-on-ARM quality | **Already have** (the other side of the trade) | GPUI native (`docs/PLAN-roadmap.md:251`) makes each OS a port, but pile's iPhone is fast already (113 ms to typing, `:81`). Heptabase users complain about *quality on the platform they have* (iPad freezes, a "clunky" phone app) more than about a missing platform `[INFERENCE from §1.9]`. That backs "iOS well before more platforms". |
| L2 | Android on the same day as iOS, then features late (PDF annotation iOS-only) | **Avoid** (launching a lagging copy) | If Android comes, it should be when it can match iOS at launch, not as a capture shell. A capture-only mobile v1 (2023-03) was quickly replaced and is remembered as "very limiting" (2023 AMA). |
| L3 | A web app used for work computers and as the troubleshooting reference ("check the web app") | **Adapt (later)** | `pile-merge` already builds for wasm32 (`docs/PLAN-sync.md:64`). A read-only web reader that opens your bucket with the recovery words would give the "work computer" use and a second opinion on sync without a server holding plaintext `[INFERENCE: design not checked]`. |
| L4 | Windows (and Linux) from the start; Windows-on-ARM requests | **Open** | `docs/PLAN-roadmap.md:288` parks Linux and Windows "after the core". Heptabase's users include many Windows users (Reddit threads mention PC and Windows 11 often) `[INFERENCE]`; for a journal, Windows likely matters more than Android. See question 5. |
| L5 | The iPad app installed on a Mac by mistake (an App Store listing for Apple Silicon) | **Adopt (as a check)** | When pile-ios ships on the App Store, opt it out of "iPad apps on Mac" so nobody installs the phone app on a Mac by mistake ([help](https://support.heptabase.com/en/articles/15218141-use-the-mac-desktop-app)). |

### 3.8 Support

| # | Heptabase idea | Verdict | For pile, concretely |
|---|---|---|---|
| U1 | Support capacity is the limit on discounts, on fixing rare bugs, and on growth | **Adopt (as a design constraint)** | For one person, every flow that needs support is a cost: the Cloudflare card step (`sync-offering.md:111-115`), recovery, deleting a device. pile already makes recovery and devices self-service (`docs/PLAN-sync.md:474-597`). Keep "nothing needs Sahil" as a rule for hosted sync too: deleting an account, exporting a bucket and turning the lock off are all buttons. (The lock is `sync-offering.md` §5.6.) |
| U2 | Stated hours and a 24-hour reply target | **Adapt** | If paid setup is offered (`sync-offering.md:246-256`), publish a modest promise ("replies within 2 working days") rather than none. |
| U3 | Many actions gated behind support (restore, sync on, deleting an account, the APK) | **Avoid** | Each gate in Heptabase guards a fragile path. pile should fix the path instead. |

### 3.9 Product focus and the agent

| # | Heptabase idea | Verdict | For pile, concretely |
|---|---|---|---|
| A1 | A pivot to AI "at its core", then a backlash ("don't want to 'outsource thinking'", AI buttons "annoying and distracting") | **Avoid** (the sprinkling) / **Already have** (opt-in) | pile's agent lives in threads you open with ⌘L (`docs/PLAN-roadmap.md:78`), and nothing in the page changes unless you apply it (`:22-26`). Keep it that way: no AI buttons on the day page and no AI-written content that wasn't asked for. Many journal users never want the agent, so pile should be complete without it. That's the group Heptabase lost. |
| A2 | Narrow, stated scope ("we won't build anything that's not helpful for this purpose"), sending off-scope asks to other tools | **Already have** | "Is it a piece, or one person's behaviour?" (`docs/PLAN-roadmap.md:39-40`). Put that sentence on the public roadmap page too, so declined requests point to it. |
| A3 | No API for years, then MCP and a CLI driving the running app when agents became the consumers | **Already have** (the plan) | pile's files are the API, and MCP/ACP are planned (`docs/PLAN-roadmap.md:87`, `:236`). Heptabase's CLI "works through the running desktop app" because its database is private; pile doesn't need that. |

---

## 4. Open questions for Sahil

1. **A public roadmap and changelog now, or at the first outside user?** Lean: now, small. A pile.quest page made
   from the Status table (Working / Next ≤ 5 with the dates they entered / Not now / Shipped with a date and a
   clip), plus `CHANGELOG.md` required by `scripts/release.sh` (R1–R3).
2. **A founding price for hosted pile Sync, kept forever?** Lean: yes, written in the terms at launch (P2).
3. **Regional pricing for hosted sync, or rely on the free bring-your-own path?** The answer depends on whether
   R2's card step works in the countries that matter to you (P5).
4. **Which community venue, and when?** GitHub Discussions, Discord or none, and whether a curated *skills
   gallery* is part of the skills milestone (C1, C2).
5. **Which platform after iOS?** Windows (a journal on a work PC), Android, or a read-only web reader on
   `pile-merge`'s wasm build (L3, L4). Heptabase's history suggests doing the platform you have well before adding
   the next one.
6. **What support promise, if any?** With paid setup: a stated reply time; without it: GitHub issues only (U2).
7. **Write "sync can always be turned off and on without loss; local snapshots are never removed" into
   `PLAN-guarantees.md` as a tested guarantee?** (D1). This is the promise Heptabase had to withdraw.
