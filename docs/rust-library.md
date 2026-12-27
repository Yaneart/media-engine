# ME01. Rust library for yaneMedia

[B04 dependency and checks](#me01-07-cargo-consumer). The reference is
[core](../packages/core/src/index.ts) and [providers](../packages/providers/src/index.ts)
at version 2.0.1, repository revision `a57a291`. The TypeScript packages remain available
to the SDK, API and existing applications.

## Library boundary

The Cargo library resolves external identities, normalizes and merges provider responses,
maps anime releases to canonical seasons, and exposes search, details, related titles and
availability. Consumers need both final availability and a cancellable stream of snapshots.
The host supplies provider configuration, credentials and network policy.

yaneMedia owns its database, public identifiers, editorial catalog, application caches,
HTTP responses, SSE framing and playback policy. The library must be usable in a process
without NestJS, PostgreSQL or a torrent runtime.

## Compatibility checks

Use the same sanitized provider responses, request inputs, clock and completion order in
both implementations. Record which providers the host enables, including optional ones.
Keep live credentials and signed URLs out of fixtures and logs.

| Scenario              | Evidence required before integration                                                                   |
| --------------------- | ------------------------------------------------------------------------------------------------------ |
| Identity and search   | Compare strong ID matches, conflicts, deduplication, ranking and pagination.                           |
| Details and relations | Compare provenance, missing fields, partial failures, related titles and episode offsets.              |
| Availability          | Compare source order, direct and embed results, intermediate snapshots, final result and errors.       |
| Failure and recovery  | Exercise timeouts, cancellation before and after the first result, cache expiry and provider recovery. |

Before integration, record the reviewed Cargo revision, reproducible comparison commands,
remaining limitations and resource measurements. Resolve unexplained differences before
yaneMedia switches providers. Keep the TypeScript implementation available for rollback.

## ME01-01 consumer inventory

Observed on yaneMedia `bc60884` with both packages pinned to 2.0.1. Paths below
are relative to its `backend/src/media/`. Home and Public share `media.module.ts`
and `media-engine.config.ts` through ApplicationModule. The host enables debug
and counts provider results for search, details and relations with
`media-provider-diagnostics.ts`. Registration depends on trimmed settings in each
deployment. The engine selects eligible providers by operation, type and lookup.
Server torrent playback in Home and local playback in Public stay outside this library.

Use TypeScript as evidence of existing behavior. For each port, identify the consumer,
preserve required outcomes, test intentional fixes against the original case and
document omissions. Avoid copying unused adapters, redundant work or implementation
details solely to match a trace. Keep the original baseline for review.

### Calls and ownership

- `media.service.ts` calls `MediaEngine.search` with Russian language, optional title,
  type, genre, year, minimum rating, limit and offset (window up to 250).
  Country discovery and other direct site HTTP calls are separate.
- `getDetails` takes external IDs and optional type for cards, summaries, anime
  traversal and playback. Cards use Russian, playback preparation omits language
  and can pass a signal. The host checks catalog identity and removes redundant MAL
  alongside exact Shikimori for known anime. AniLiberty can request Russian details
  with a signal through `anime-streaming-titles.ts`.
- `getRelatedMedia` uses anime IDs, Russian and limit 100. Shikimori REST and
  AniList supply relations. The host follows reciprocal links and handles gaps.
  The only extra runtime package import outside the factory is
  `mapAnimeReleasesToCanonicalSeasons` from core in `anime-season-chain.ts`.
  It maps release and season episode counts to season numbers and offsets.
  The host tries shorter prefixes and rejects conflicts with declared seasons.
  Other imports outside composition supply types only.
- `getAvailability` and `getAvailabilityProgressively` take type, IDs, title,
  optional year, anime kind, season, episode, absolute number and release selection,
  plus playback user agent. The stream accepts cancellation. Keep source order,
  translations, access, episodes, pending and complete states. The host maps DTOs,
  handles cached embeds and frames SSE. No SDK server, torrent providers, IMDb
  dataset, KinoBD or other unregistered exports are required by these calls.

### Registration and budgets

[IdentityResolver](../packages/core/src/identity/resolver.ts) runs inside core.
All five sources register without keys, with 10 s overall and 5 s per source.
In order, Wikidata accepts IMDb/TMDB/Kinopoisk/Wikidata for non-anime or AniList/MAL
for anime, AniList accepts anime AniList/MAL, Shikimori and Shikimori Cinema each
accept anime Shikimori/MAL, and Aderom accepts non-movies with Kinopoisk.

All eight metadata adapters register for search and details. The two primary
adapters report `PROVIDER_UNAUTHORIZED` on requests without their setting.
The others are fallback routes.

| Provider          | Types         | Setting                           | Budget (ms) |
| ----------------- | ------------- | --------------------------------- | ----------- |
| tmdb-official     | movie, series | TMDB_API_KEY                      | 3500        |
| shikimori-graphql | anime         | MEDIA_ENGINE_SHIKIMORI_USER_AGENT | 3500        |
| tmdb              | movie, series | none                              | 3000        |
| cinemeta          | movie, series | none                              | 15000       |
| shikimori         | anime         | none                              | 5000        |
| anilist           | anime         | none                              | 5000        |
| tvmaze            | series        | none                              | 5000        |
| wikidata          | movie, series | none                              | 5000        |

Streaming registration order follows the table. A missing or blank key skips that
row. Each gets 10000 ms except VideoHUB (20000 ms).

| Provider             | Required setting | Output                 |
| -------------------- | ---------------- | ---------------------- |
| kodik-streaming      | KODIK_API_KEY    | embed                  |
| filmix-streaming     | FILMIX_API_KEY   | MP4 movies and series  |
| collaps-streaming    | COLLAPS_API_KEY  | embed                  |
| alloha-streaming     | ALOHA_API_KEY    | embed                  |
| mirage-streaming     | MIRAGE_API_KEY   | embed                  |
| aderom-streaming     | none             | embed series and anime |
| aniliberty-streaming | none             | anime HLS              |
| veoveo-streaming     | VEOVEO_API_KEY   | HLS                    |
| veoveo-embed         | VEOVEO_API_KEY   | embed                  |
| videohub-streaming   | none             | MP4                    |

The host wraps episode lookups for Collaps, Alloha, Mirage, VeoVeo direct and
VideoHUB in `anime-streaming-releases.ts`. Host policy covers MediaEgress, redirect
limits (0 for the three keyed embed factories, 3 for Aderom/AniLiberty, default 2
otherwise), explicit public token URLs for Alloha, Mirage and VeoVeo embeds, and
Filmix's HTTP token exception with optional `FILMIX_API_BASE_URL`. Keep these
exceptions opt-in and credentials out of diagnostics. When both proxy routes
are enabled, host header budgets for replayable requests are 900 ms for metadata,
1900 ms for streaming and up to three 1500 ms attempts for Shikimori. Transport
failure can trigger direct fallback. A successful fallback pauses Happ for that
origin for 15 s. These limits are separate from engine timeouts.

[Core](../packages/core/src/engine/engine.ts) shares a provider budget across calls
within an operation. The host sets a 20 s default. Routed details also impose
6 s overall for the route, 2 s primary including a possible retry, up to 3.5 s
fallback within the remaining time. The circuit breaker defaults to three transient
failures, with host recovery after 10 s. Shared MemoryCache defaults to 500 entries,
5 min TTL and 30 min stale TTL. Host `media-engine-cache.ts` caps clean empty
searches at 15 s without stale and skips failed empty searches. Recoverable details
(warnings, failures, stale or missing movie/series backdrop) get at most 15 s
fresh. `YANEMEDIA_CATALOG_SYNC=1` skips those writes and stale details reads.

[Error codes](../packages/core/src/errors/types.ts) distinguish invalid query,
provider and unknown failures. Preserve provider name, retryability, timeout,
unauthorized, rate limit, unavailable, invalid or excessive response, unsupported
and generic failures. Keep cancellation distinct. The host reads failures from
meta or error cause, handles stale and partial results and maps engine
`PROVIDER_ERROR` to 503, also empty search with failures. A failed availability
lookup can still use cached embeds. Other errors propagate.

### Offline comparison

From media-engine with installed workspace dependencies and built core/providers
(`pnpm --filter @media-engine/core build` then `pnpm --filter @media-engine/providers build`
if needed), run on Node 26.15.1 with network access denied.

```sh
node --permission --allow-fs-read=. scripts/rust-baseline.mjs
```

The [runner](../scripts/rust-baseline.mjs) checks the [reference](rust-baseline.json)
by value, including array order. Use `--print` for a candidate or pass a JSON path
to check a copy. The revision identifies the original TS source. Review differences
before changing any fixture. The runner uses no environment settings or live keys.

The nine cases isolate AniList identity, Shikimori REST search with GraphQL
enrichment, details, sequel, season mapping, and both availability APIs in two
completion orders. Streaming doubles finish at logical times 10/20/30 ms with
one failure between successes. The first option follows completion, final order
follows registration. After failure the visible options repeat but pending providers
change. ME01-05 preserves both snapshots. AniList receives the same POST twice
while IDs expand. ME01-03 reuses the first successful response.

This is a starting sample. Extend it for conflicts, remaining adapters, configured
and missing credentials, cache, real deadlines and cancellation in ME01-02–06.
It does not measure latency or exercise the host, real services or Rust.

## ME01-02 standalone library

The [Cargo crate](../rust/Cargo.toml) is an unpublished prototype. From media-engine
with Rust 1.101.0 and the locked Cargo dependencies cached, run

```sh
cd rust
cargo run --locked --offline --example related
cargo test --locked --offline --test related
cargo clippy --locked --offline --lib --example related --test related -- -D warnings
```

On a fresh machine, first run `cargo fetch --locked` in `rust/`. The
[example](../rust/examples/related.rs) uses an inline response. Only the
[comparison test](../rust/tests/related.rs) reads the saved TS reference.
Neither needs Node, a server, database, credentials or playback software.
Tokio runs the example and async tests only.

The [public types](../rust/src/lib.rs) keep external IDs as strings keyed by
namespace. Source attribution includes provider, IDs and URL. A partial result
retains successful data and lists individual failures under `meta.providers.failed`.
Total failure returns `Error::Providers` with the causes. The host supplies a
monotonic clock in milliseconds and an HTTPS GET that bounds the body and maps
transport errors to sanitized failures. Signal cancellation with `Error::Cancelled`
or drop the operation. The GET must release its resources on drop.

The [first operation](../rust/src/related.rs) covers the Russian Shikimori anime
lookup used by both modes of yaneMedia for season traversal. Supply a positive
decimal Shikimori ID and a limit of 0–100. Other IDs pass through in the query.
The adapter applies the limit before decoding individual records and skips
invalid anime IDs. Only equal IDs with the same relation kind coalesce. The first episode count
wins on conflict. A missing release status stays absent, so the host cannot infer
a playable season from episode count alone. The comparison checks the complete
ME01-01 request and result, including order, attribution and omitted fields.

This slice excludes poster and rating enrichment unused by the season chain.
It does not implement general ID resolution, multiple providers, production HTTP,
debug timing per provider, caching or deadlines. Extend coverage in ME01-03–06
before integration. The TS packages remain unchanged.

## ME01-03 identity and merge

Both yaneMedia modes pass provider IDs to the same engine before search enrichment,
details and playback. The host checks catalog type and year, strips redundant MAL
when opening an exact Shikimori release, and limits registry IDs for episodic anime.
Public routes, work keys, registry aliases and their persistence stay with the host.
The process-local TS canonical index and unregistered KinoBD source are unused.

- [resolve_identity](../rust/src/identity/mod.rs) accepts the SDK namespace spelling
  (including `aniList`, `myAnimeList`, `worldArt`, `tvdb`, `wikidata`).
  [Adapters](../rust/src/identity/adapters.rs) convert wire names such as
  `idMal`, `myanimelist_id`, `worldart_id` and Wikidata properties. Use
  `IDENTITY_SOURCES` for the host order. A record must echo the lookup ID.
  A contradiction with an initial ID excludes the whole record. Disagreement
  about a new ID excludes that namespace. Evidence records the source and anchor.
  `confirmed` distinguishes external confirmation from an input alone. When type
  is missing use `unique_identity` on the confirmed candidates (anime only for
  anime IDs, otherwise movie, series and anime). Preserve input on ambiguity.
- [merge_search and merge_details](../rust/src/merge.rs) operate on canonical
  provider candidates. IMDb, TMDB, Kinopoisk, Shikimori and MAL are strong.
  A shared strong ID takes precedence over another conflicting ID with a warning.
  Otherwise grouping requires common normalized titles, same year and compatible
  type. Anime and series can share a title group and keep anime semantics.
  Details reject a year gap over one, independently of the site's stricter
  catalog check. The first prioritized provider supplies the ID and year when
  present. Russian titles use query matches in search and independent provider
  support in details. Members and field origins remain available to the caller.
  The host uses Russian or no language. Ranking, other metadata, search windows
  and provider orchestration belong to ME01-04, playback to ME01-05.
- The transport accepts JSON, sends a JSON POST when a body is supplied and
  enforces the request byte limit. Lookups currently run sequentially against a
  snapshot per pass (three passes, twelve adapter calls). Failures can retry after
  ID expansion. Concurrent scheduling, deadlines, cross-request caching and
  cancellation under load remain for ME01-06.

From the crate directory, with Node 26 and both TS packages built, run
`cargo test --locked --offline --test identity --test related -- --include-ignored`.
The opt-in comparison runs [the TS reference](../scripts/rust-identity.mjs)
with network access disabled and replays the same responses. It checks request
URLs and bodies, ID evidence, provider order within groups, identity fields and
warnings before ranking. Repeated adjacent diagnostics count once, as the engine
deduplicates warnings. The original ME01-01 snapshot is unchanged.

Intentional differences covered by [regressions](../rust/tests/identity.rs):

- AniList 202 adds MAL 101. TS posts the same query twice because its key includes
  all IDs. Reuse successful responses within one resolution, including Shikimori
  when the same numeric path serves a different anchor. Recheck the anchor and
  preserve both pieces of evidence. A changed GraphQL variable requires a new call.
- With TMDB 42, no ID, then TMDB 43 at equal title and year, TS hides a distinct
  work by joining through the middle row. Check every member for conflicts on
  title-only joins. Keep the two works separate.
- When Aderom contradicts the MAL link used to discover AniList 202, TS can
  confirm 202 from itself on the last pass. Rebuild from reachable anchors and
  drop orphaned evidence before another lookup or registration.
- Two identical Cinemeta rows can outvote a higher-priority TMDB title in TS.
  Count each provider once per normalized Russian title while retaining member
  attribution. The tie then goes to TMDB.

## ME01-04 search, details and relations

[MetadataClient](../rust/src/metadata/mod.rs) registers the eight metadata
providers in the host order above. Pass a bounded JSON transport as in the
[comparison tests](../rust/tests/metadata.rs). An IdentityRequest describes a
GET or a JSON POST. The transport attaches the TMDB api_key and Shikimori GraphQL
User-Agent only to their respective origins. Set tmdb_configured and
shikimori_configured to reflect those settings. Missing settings produce
PROVIDER_UNAUTHORIZED on use. Return JSON null for an absent details document
(HTTP 404), provider failures for transport errors and Error::Cancelled on abort.
The host owns egress, redirects, and time limits. No real credentials or live HTTP
are used by the comparison.

- Search accepts Russian or omitted language. Apply the provider window first,
  rank groups using title relevance, votes, ratings, IDs and source support,
  then apply final filters and pagination. A page is at most 100 items within
  the first 250. Keep failures alongside usable results. Both deployments use
  this distinction for empty searches. Russian routed search excludes standalone
  AniList discovery. It can still contribute IDs, details, artwork and relations.
- Details prefer a complete primary result, then a compatible fallback or a
  composite with a localized text anchor. The single-provider reference also
  exercises the legacy path for sparse responses. Source IDs and identity
  evidence are separate. Fields use HTTPS image URLs and genre names. For anime
  the release date supplies airedOn, and anime_episodes yields consecutive
  episode and absolute numbers without allocating a provider-sized array.
  Both TMDB adapters require each supplied TMDB and IMDb ID to match.
  Genre keys normalize hyphens, underscores and spaces, including the Sci-Fi,
  Reality-TV and Talk-Show values sent by the catalog.
- Related titles retain the fields used by anime-season-chain, including type,
  kind, status, year, aliases, episode counts and source IDs. Artwork and ratings
  on links, SDK debug ranking explanations and raw provider payloads are omitted.
  [Season mapping](../rust/src/seasons.rs) requires exact contiguous counts,
  permits future seasons and rejects zero, overflows and incomplete partitions.
  The host filters specials, handles ambiguous branches, validates declared
  seasons, chooses prefixes and registers works. IDs outside the GraphQL Int
  range produce a local AniList failure and preserve Shikimori relations.
- [Offline TS reference](../scripts/rust-metadata.mjs) checks the original
  page-size defect. With page-relative offsets, Shikimori discovery for offset
  50 and limit 2 requests sizes 50 then 2, repeats records 3 and 4 and returns
  an empty page. Rust keeps size 50 and returns 51 and 52. This fixture models
  page arithmetic without asserting behavior of the live endpoint.

From rust/ run
`cargo test --locked --offline --test metadata --test related --test identity -- --include-ignored`
with the built TS packages and Node 26. The comparison covers 44 SDK operations,
the page regression and nine partitions. It checks request paths, parameters,
GraphQL variables, SPARQL selectors, provider summaries, result counts and consumer fields.
The original ME01-01 snapshot stays unchanged. The 503 relation case compares
the final failure and ignores the repeated TS attempt. Calls are sequential.
Retry policy, scheduling, elapsed time, shared cache, recovery and cancellation
under load belong to ME01-06. This matrix does not establish parity on every
upstream payload, locale collation tie or combination of enrichment providers.
B04 owns HTTP DTOs, host fallback, diagnostics and the actual switch.

## ME01-05. Playback sources

Both yaneMedia modes use the same ten adapters in the registration table above.
[Playback](../rust/src/playback/engine.rs) accepts a host clock in Unix milliseconds,
a playback user agent, verified AniLiberty aliases and a transport. Pass a
[StreamQuery](../rust/src/playback/query.rs) and the ME01-04 metadata client
to `availability` for the merged JSON value or to `progressively` with a callback
for complete JSON frames. Keep the callback short. The host owns the runtime,
SSE, cancellation, cached iframe fallback and mediaRef. It also chooses which
release suffixes, split parts and alternate titles are safe to try in B04.
For AniLiberty, `anime_titles: None` uses the original title. An explicit list
replaces the entire search order so a later part can skip the unqualified
franchise title. The query takes the nested IDs used by MediaService. SDK-only provider filters,
top-level ID shortcuts and locale controls are outside this consumer contract.

- Configure synthetic or operator-supplied keys through StreamingConfig. Blank
  keys disable the corresponding providers. Set `allow_public_embed_tokens`
  only for approved Alloha, Mirage and VeoVeo tokens. Filmix requires a host
  device ID of 16 hex digits and HTTPS or explicit `allow_filmix_http`.
- StreamRequest contains sensitive URLs. The host must bound responses, check
  DNS, redirects and egress, and supply a sanitized single-provider failure on
  errors. Return parsed JSON, a string for VeoVeo iframe HTML, or a non-null
  success marker for the Aderom embed. Return null for optional_404 misses.
  For manifest probes close the body and return the final url and contentType.
  Never log raw requests. The engine checks output URLs and catalog coordinates.
- Identity expansion uses ME01-03. Anime episodes require external confirmation
  before using cinema IDs. For other missing IDs, a title search can add a
  unique candidate ID if existing IDs agree and a shared ID or title and year
  match. This path uses the ME01-04 title search and checks IDs after retrieval.
- Providers run concurrently. VideoHUB resolves up to four entries at once
  and emits playable results before completion. Options follow registration
  and playlist order. Equal player kind, access and episode share a target
  with all attributions. A failed provider can change pendingProviders and
  diagnostics while leaving options unchanged. Keep that frame. All providers
  failing yields an ordered error. No matching provider is a successful empty
  lookup with identity degradation where appropriate.
- [VeoVeo regression](../scripts/rust-embeds.mjs) preserves the TS HLS result
  for a matching Kinopoisk ID and conflicting IMDb ID. The iframe rejects
  this title. Rust rejects it in both paths before querying episodes, avoiding
  playback of a different work. A missing secondary ID remains acceptable.

From rust/ with Node 26 and built TS packages run
`cargo test --locked --offline --lib --test playback -- --include-ignored`.
The [adapter tests](../rust/src/playback/tests.rs) replay 77 synthetic cases
from [anime](../scripts/rust-anime.mjs), [direct](../scripts/rust-direct.mjs)
and [embed and HLS](../scripts/rust-embeds.mjs) fixtures. The
[engine comparison](../scripts/rust-playback.mjs) runs Collaps, Alloha and
VideoHUB in two completion orders and compares both ordinary results and all
eight progressive frames. No external service or credential is required.
VeoVeo probes run sequentially within a provider. Expiry uses the provider
start time. Scheduling, timeout budgets, cache, retries and cancellation under
load remain in ME01-06. No live playback or browser checks were performed.

## ME01-06 cache, limits and cancellation

Use [Engine](../rust/src/runtime/mod.rs) in a Tokio runtime with time enabled.
Create one instance per immutable configuration and credential set. Clone it
across requests. The older MetadataClient and Playback entry points still support
isolated adapter tests without shared state. The two transport functions take
owned requests and must release all network work when dropped. The host enforces
egress, response sizes, per-origin pacing and Retry-After. It attaches metadata
credentials by provider. Keep URLs and cache contents out of logs.

- The shared 500-entry LRU keys each operation by its input, including language,
  filters, page or episode and IDs. Playback adds the trimmed user agent and
  ordered anime title overrides. Each caller gets its own copy. Equal ordinary
  reads share work even on errors. Dropping the final waiter drops pending work.
  Progressive calls run independent streams. A cached final answer emits one
  complete frame. Transport cancellation stops parallel metadata work immediately.
- Fresh metadata lasts five minutes. Routed search and details return stale
  snapshots for another 30 minutes with one background refresh. Relations use
  stale data only after all failures are retryable. Check cached, stale and
  providers on MetadataResponse. Empty clean searches last 15 seconds without
  stale. Failed empty searches and failed identity lookups are retried on demand.
  Recoverable details last 15 seconds. EngineConfig.fresh_details suppresses
  these writes and all stale details for catalog sync. Identity evidence is
  keyed by source, type and anchor. A confirmed anchor lasts one hour, even
  if no other ID was found. An absent or mismatched anchor lasts five minutes.
  Resolve IDs before selecting the details route and cache key. Keep identity
  provenance specific to each caller. Source failures bypass cached details.
- No stale video. Degraded results bypass the final cache. Otherwise use the
  earliest link expiry less one second, or five minutes without expiry.
  VideoHUB separately retains up to 256 playlists and sources by ID and agent.
  Reusing a source preserves its original expiration even after a degraded embed.
  When rebuilding a response, refresh a VideoHUB source with at most 21 seconds
  left. The longest provider may consume 20 seconds before the final frame.
  The SDK checks a one-second margin on read, so Rust can request a new link
  earlier to avoid handing the player an expired URL after a slow neighbor.
- [Limits](../rust/src/runtime/limits.rs) allow two active calls and 100 queued
  per metadata or streaming provider. Queue time counts toward the provider
  budget. Three consecutive retryable failures block calls for ten seconds,
  followed by one exclusive probe. Cancellation releases the probe. Identity
  sources run in parallel per pass with five seconds each and ten overall.
  Discovery and related providers run concurrently in registration order for
  merging. Routed details keep sequential fallback and the 2/3.5/6 s budgets.
- Primary search retries transient failures once if every primary failed.
  Primary details retain the first failure in diagnostics after a successful
  retry. Adapters using the SDK default HTTP retry have one additional attempt
  after 150 ms within the same deadline. Rust uses a fixed delay for reproducible
  tests. The TS helper adds jitter and reads headers. The Rust transport contract
  exposes sanitized failures only, so B04 must handle server-directed delays.
  Do not stack another generic retry in the host.

Run [the offline checks](../rust/tests/runtime.rs) from rust/ with built SDK
packages and Node 26. The [reference](../scripts/rust-runtime.mjs) runs without
network permissions. Use Linux for the isolated peak RSS measurement.

```sh
cargo test --locked --offline --test runtime -- --include-ignored
cargo test --locked --offline --test runtime playback_metrics -- --ignored --nocapture
```

Twelve Shikimori reads including concurrent callers, expiry, 503, 401, timeout,
open circuit and recovery gave the same ten HTTP requests, cache flags, relation
counts and error codes. TMDB Official recovered on attempt two. Both engines
cancelled before the first response and between snapshots. Rust tests additionally
check a surviving neighbor, 102 occupied slots including the queue, cancellation
of a recovery probe, short TTLs, eviction and signed URL expiry.

Cold playback on Linux, one warm-up then ten new engines per runtime, 33 calls
each. Collaps responds after 10 ms, VideoHUB playlist after 30 ms and its video
immediately. Median time from call to first option and completion, peak process
RSS including runtime and harness, Rust debug build with symbols disabled.

| Runtime      | First option | Complete |   Peak RSS |
| ------------ | -----------: | -------: | ---------: |
| Node 26.15.1 |     12.05 ms | 34.79 ms | 86,444 KiB |
| Rust 1.101.0 |     11.43 ms | 31.92 ms |  7,960 KiB |

These measurements describe synthetic local scheduling. They exclude TLS,
external providers, host fallback, SSE and real player startup. Repeat in B04.

## ME01-07 Cargo consumer

For yaneMedia B04 pin the library source in both Home and Public. The version
alone cannot identify a private, unpublished build. Use a checkout or mirror
that contains this commit. The host must retain its own Cargo.lock and review
any changes from the [tested resolution](../rust/Cargo.lock).

```toml
[dependencies]
media-engine = { git = "https://github.com/Yaneart/media-engine.git", rev = "3c8ccd863bbde1faf9d68f953834073d466271fd", version = "=0.1.0" }
```

The [manifest](../rust/Cargo.toml) uses edition 2024, futures-util, serde,
serde_json with preserve_order, time, tokio, unicode-normalization and url.
Lock SHA-256: `d6d81f19bfe9791294bae89ae0aea0f94050d67dc059bb00abd5d29a9eaf164b`.
Tested locally on Linux with Rust/Cargo 1.101.0 and Node 26.15.1. From the
repository root with built 2.0.1 packages as in [offline comparison](#offline-comparison)
and the locked crates cached (prepare with `cargo fetch --locked --manifest-path rust/Cargo.toml`):

```sh
./scripts/rust-consumer.sh
```

The [runner](../scripts/rust-consumer.sh) exports the pinned Rust sources and
reference from local Git into a temporary directory, builds the library without
dev features, then runs the public API tests in a fresh path consumer with an
empty initial target. The consumer adds serde_json, tokio and url for tests.
Cargo runs offline and the Node references run with read-only permissions and
no network. No remote Git fetch, Axum, PostgreSQL or live provider is tested.

- AniList matches the evidence with one successful POST. Shikimori compares
  projected card and detail fields and full relations. The season fixture checks
  both offsets for releases 6 + 6 + 12 mapped onto seasons 12 + 12.
- The Rust API registers concrete adapters. The four TS double scenarios use
  anime by title, while [the adapter comparison](../scripts/rust-playback.mjs)
  uses a movie with Kinopoisk ID. Compare option kinds, provider roles, failures
  and retryability, pending lists and final status at each completion. Alloha
  rejects a credential instead of a generic failure, and the Collaps embed has
  unknown validation. VideoHUB emits one additional partial frame per order.
  Rust matches the complete concrete TS responses, including both extra frames,
  exact errors and the repeated options after failure. The doubles' clock,
  credentials and URLs are fixture-specific.
- Keep the identity, pagination, playback and expiry corrections documented
  above. The host still owns HTTP policy, release selection, public DTOs, SSE,
  catalog writes and browser playback. See ME01-06 for synthetic measurements.

Keep the existing NestJS build with both TS packages for rollback. During the
B04 rehearsal stop Rust admissions and background work, drain or cancel streams,
then restore routing and single ownership of jobs to NestJS. Verify old and new
links, published files and database state. Routing alone cannot undo writes.
