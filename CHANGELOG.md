# Changelog

All notable project changes are recorded here.

This project follows semantic versioning from `1.0.0` onward. Earlier `0.x` releases could include
documented breaking changes.

## Unreleased

## 2.0.1 - 2026-11-27

### Fixed

- Rutube movie discovery skips videos that explicitly block embedding and tries the
  next exact catalog match.

## 2.0.0 - 2026-11-13

### Breaking changes

- Removed the exported DDBB, Vibix, VideoSeed and HDVB provider factories and their
  adapters. Remove their imports and registrations when upgrading. The reference
  API no longer registers them, and their environment settings were removed.
- Core, Providers and SDK move together to 2.0.0; the REST contract remains 0.20.0.

### Added

- Added `veoVeoEmbedProvider()`, a separate optional iframe player using the same
  operator-issued VeoVeo token as direct HLS. Public iframe token exposure requires
  `allowApiKeyInEmbedUrl: true`. Identity is checked against the native catalog;
  translations and series episodes stay inside the player. Exact episode requests
  remain the responsibility of the direct HLS provider.
- Reference API flags: `MEDIA_ENGINE_VEOVEO_EMBED_ENABLED` and
  `MEDIA_ENGINE_VEOVEO_EMBED_ALLOW_API_KEY_IN_EMBED_URL`, both false by default.

## 1.14.0 - 2026-11-13

### Added

- Independent authenticated Vibix, Collaps, Alloha, VideoSeed, Mirage and HDVB
  streaming providers, without DDBB requests. Providers verify returned external
  IDs and content type before exposing HTTPS embeds and translation/quality labels.
- Alloha, Mirage and VideoSeed accept native TMDB/IMDb/Kinopoisk lookups.
  Vibix/Collaps use Kinopoisk/IMDb; HDVB uses Kinopoisk. Other IDs use Core's
  existing verified identity resolution rather than unsupported upstream filters.
- Collaps, Alloha, Mirage and VideoSeed expose episode catalogs and exact episode
  selection with existing anime coordinate proofs. Vibix and HDVB keep episode
  selection inside their player. Vibix supports the official SDK's `embed_code`
  format and a configurable public player origin when `iframe_url` is empty.
- API keys remain server-side by default. Upstreams returning a shared credential
  in iframe URLs require a separate `playerToken` or explicit
  `allowApiKeyInEmbedUrl` opt-in. Public diagnostics never retain credential-bearing
  request URLs or upstream errors.
- Reference API/Compose support the six providers' keys and settings, plus
  `MEDIA_ENGINE_DDBB_STREAMING_ENABLED=false` for direct-only configurations.

## 1.13.6 - 2026-11-08

### Fixed

- Episodic anime streaming no longer depends on distribution kind (TV, ONA, OVA,
  specials, or an unspecified kind). Explicit movies keep their non-episodic contract;
  verified external identity and exact episode coordinates remain required.
- Seasonal anime catalogs verify the gap-free prefix through the requested episode.
  Additional episodes or incomplete later seasons no longer hide already verified
  sources. Split-release and arc-only catalog mapping remains available when needed.

## 1.13.5 - 2026-11-08

### Fixed

- DDBB now falls back from `p2.ddbb.lol` to `a.ddbb.live` on lookup failures, reserving time
  for the fallback and recording the successful endpoint in provenance. Custom endpoints can
  supply bounded `fallbackBaseUrls`; valid empty results and caller cancellation do not fail over.
- VeoVeo resolves Kinopoisk and IMDb IDs directly through its own authenticated iframe and
  verifies the returned content ID against its catalog, removing the DDBB discovery dependency.
  Pass your provider-issued `apiKey` to `veoVeoStreamingProvider()` or set server-only
  `VEOVEO_API_KEY` together with `MEDIA_ENGINE_VEOVEO_STREAMING_ENABLED=true` in the reference API.
  Lookup tokens are excluded from output and errors; missing tokens report `PROVIDER_UNAUTHORIZED`.

## 1.13.4 - 2026-10-28

### Fixed

- VideoHUB high-resolution MP4 labels now match the decoded resolution tiers: its legacy
  `mpeg2kUrl` field carries 4K video, while `mpeg4kUrl` carries 2K video. Both tiers include
  a nominal height so quality selection sorts them correctly, including cropped cinema encodes.

## 1.13.3 - 2026-10-09

### Fixed

- Empty official filter discovery now falls back to legacy metadata providers, preserving results
  for genres outside the official TMDB taxonomy.

## 1.13.2 - 2026-10-09

### Changed

- Official TMDB and Shikimori GraphQL primary providers now serve year, genre, and minimum-rating
  discovery directly, avoiding slower legacy metadata fallback for supported catalog filters.

## 1.13.1 - 2026-10-09

### Changed

- Generic TV-anime Kodik queries now return the exact-ID player-managed embed so applications can
  use Kodik's internal translation and episode controls. Exact episode queries retain strict
  canonical season, episode, absolute-episode, and split-release validation.

## 1.13.0 - 2026-10-08

### Added

- Direct official TMDB and Shikimori GraphQL primary metadata providers, coherent primary/fallback
  routing, verified five-minute fresh plus thirty-minute stale snapshots, and additive metadata
  provenance.
- Additive streaming provenance distinguishes discovery adapters from upstream players and retains
  every observation when equivalent playback targets are deduplicated.
- A server-owned, provider-issued token can enable direct Kodik iframe lookup by exact
  Kinopoisk/IMDb/Shikimori identity, including translations and verified series/anime episodes.
- Repeatable metadata resilience, primary metadata, direct Kodik, and Kodik rollout gates cover the
  combined release. The REST/OpenAPI contract version is now `0.20.0`.

### Changed

- Complete official-primary search cards and details snapshots now return without waiting for
  optional cross-catalog identity expansion. Verified identity resolution remains on fallback,
  streaming, torrent, and legacy-ID paths that need it.
- Legacy indirect metadata providers now run only as bounded fallbacks when the configured primary
  is unavailable, incomplete, or identity-invalid.
- Public TMDB and KinoBD metadata fallback calls are capped independently so a stalled source leaves
  time for later fallback providers inside the shared deadline.
- Equivalent streaming targets prefer stronger availability and then direct discovery while
  retaining aggregate attribution and independent provider failures.

## 1.12.0 - 2026-10-01

### Added

- Anime details can expose `canonicalSeasons` from a verified series identity, and Core exports an
  exact count-partition helper for mapping ordered anime releases into user-facing seasons.
- `StreamQuery.animeReleaseEpisode` carries the selected release index, release-local episode, and
  ordered release counts. The REST API and SDK expose the same additive contract; the REST/OpenAPI
  contract version is now `0.18.0`.

### Changed

- TVmaze details load a gap-free regular-season episode catalog for exact IMDb identities.
- VideoHUB and VeoVeo independently map canonical anime episodes into provider-native season
  boundaries, while returned options retain canonical season, episode, and absolute coordinates.
- AniLiberty exact playback uses the release-local episode from the validated mapping instead of a
  franchise-wide absolute number.

### Fixed

- Typed Shikimori cinema links accept legacy `http://kinopoisk.ru` records as well as HTTPS links;
  only the numeric ID is parsed and no insecure URL is fetched.

## 1.11.3 - 2026-10-01

### Fixed

- Episodic anime details now anchor release-year filtering to the requested AniList/MAL/Shikimori
  identity, preventing series-level cinema metadata from replacing a specific anime season.
- Anime-specific episode counts now take precedence over aggregate generic-series totals, while
  Shikimori ongoing titles use the number of aired episodes when the final total is unknown.

## 1.11.2 - 2026-09-30

### Fixed

- Details merging now preserves `animeKind`, air/release dates, and age rating from compatible
  anime providers when a higher-priority cinema details result omits anime-specific fields. This
  keeps safe episodic-anime routing available for verified works such as Solo Leveling without
  weakening release-shape validation.

## 1.11.1 - 2026-09-30

### Fixed

- Episodic-anime direct providers can no longer receive cinema IDs restored by generic metadata
  search without Identity Resolver provenance.
- VideoHUB and VeoVeo now prove the requested absolute anime episode against a complete, gap-free
  seasonal catalog prefix before resolving playback. Conflicting or incomplete mappings return no
  direct result without hiding independent providers.

## 1.11.0 - 2026-09-30

### Added

- VideoHUB and VeoVeo now support exact TV-anime playback when a verified anime-native/cinema
  identity is paired with explicit seasonal and canonical absolute episode coordinates.
- Added `pnpm smoke:episodic-anime` for the live Frieren, Solo Leveling, Jujutsu Kaisen, Death Note,
  ambiguity, mismatch, anime-film, movie, and series contract matrix.

### Changed

- Core verifies episodic-anime cinema IDs through non-initial Identity Resolver provenance before
  selecting cinema-keyed direct providers. Ambiguous, conflicting, or unverifiable mappings remain
  degraded without suppressing independent anime and embed providers.

### Fixed

- Multi-season cinema catalogs no longer let an absolute-only anime request silently select the
  wrong provider season. Direct options retain `type: anime` and both seasonal and absolute episode
  identity for canonical history and progress.

## 1.10.0 - 2026-09-28

### Added

- Added a provider-independent canonical work identity with normalized external-ID aliases and
  conflict-safe process-local lookup, giving equivalent references one stable work key without
  treating a provider-native ID as canonical.
- Availability responses now distinguish `complete`, confirmed `empty`, and `degraded` results,
  identify identity, provider, and validation degradation, and retain every provider attribution
  when equivalent playback targets are deduplicated.
- Streaming queries and provider capabilities now carry anime release kind. VeoVeo and VideoHub
  accept anime films while rejecting episodic or unknown anime shapes from movie-only routing.

### Changed

- Details resolve verified identities before cache lookup and provider selection, so equivalent
  AniList, Shikimori, IMDb, and Kinopoisk references share the same resolved query and cache entry.
- Search resolves and merges a bounded candidate window before pagination, preserving ranked
  confidence and attribution while collapsing verified aliases at every requested page size.
- Verified AniList, MyAnimeList, and Shikimori statements can bridge anime to cinema IDs through
  typed Wikidata or Shikimori records without title/year guessing.
- The additive REST/OpenAPI contract version is now `0.17.0` for anime-kind routing and availability
  completeness and attribution fields.

### Fixed

- Missing required identity mappings no longer look like confirmed no-video results, retryable
  degraded availability is not cached, and one streaming-provider failure preserves independent
  successful sources.
- Docker Compose now isolates Linux workspace dependencies from Windows host package links while
  retaining lockfile-aware dependency bootstrapping.
- The private repository API production-start script now targets the actual Nest build output.

## 1.9.0 - 2026-09-25

### Added

- Added no-token Initem movie, series, and anime embeds using a confirmed Kinopoisk ID or IMDb
  fallback, plus an opt-in Aderom series/anime embed source with verified IMDb-to-Kinopoisk mapping.
- Integrated the bounded Identity Resolver into visible search cards, merged details, streaming
  availability, and ID-dependent torrent discovery. The API enables verified no-token mapping
  sources with a 4.5-second overall and 3.5-second per-source budget; optional source failures
  leave the original identity usable.
- Added exact, typed Wikidata, AniList, Shikimori, and Aderom Identity Resolver sources for
  confirmed movie, series, and anime ID mappings. KinoBD is available as an optional adapter
  pending live upstream verification.
- Added a bounded internal Identity Resolver orchestrator with multi-pass source lookup, strict
  claim reconciliation, partial failure and cancellation handling, and positive/negative caching.
- Defined the internal Identity Resolver contract with closed ID namespaces, normalization,
  source-linked provenance, and conservative conflict and ambiguity handling.
- Captured a reproducible local identity baseline for movie, series, and anime search, details,
  and availability, including provider-specific ID and timing diagnostics and the current `id`
  compatibility contract.
- A no-token TMDB Stremio addon provider supplies Russian movie and series catalog/search cards
  and details. It keeps type and external-ID checks, bounds catalog paging, and leaves Cinemeta
  available when the addon fails. Russian anime discovery loads Shikimori descriptions and
  genres in bounded GraphQL batches rather than one request per title.

### Fixed

- Russian filtered discovery ranks localized cards first, matches English filter labels such as
  `War` to Russian genres, and translates known original-language genre labels when a localized
  provider omits them. Anime details can use an AniList-discovered MyAnimeList ID to load matching
  Russian Shikimori fields without changing the requested identity.

- Cinemeta rejects ambiguous movie/series details for an untyped IMDb lookup and ignores detail
  documents whose type or IMDb ID contradicts the requested endpoint.
- Core excludes details with incompatible media types or clearly conflicting release years before
  merging fields, while retaining the supported anime and generic-series combination.

## 1.8.1 - 2026-09-21

### Fixed

- Shikimori anime details now expose the first usable full-size screenshot as the normalized
  backdrop and preserve later screenshots as stills. The default anime merge priority therefore
  prefers a landscape episode frame over AniList's unusually wide banner artwork while retaining
  the AniList banner as a fallback when Shikimori has no screenshot.
- Anime artwork merging now prefers AniList's higher-resolution `coverImage.extraLarge` for posters
  and Shikimori screenshots for backdrops when candidates do not provide dimensions. Explicit
  image dimensions still win, and movie or series artwork selection is unchanged.

## 1.8.0 - 2026-09-19

### Added

- Core now exposes bounded, cached, cancellable direct media relationships through
  `MediaEngine.getRelatedMedia()`. The provider-neutral contract preserves explicit prequel,
  sequel, side-story, spin-off, adaptation, and other relation kinds, lifecycle fields needed by
  consumers, provider attribution, deterministic strong-ID deduplication, and partial failures.
- Shikimori and AniList implement direct anime relationships through their official APIs.
  Manga-only entries are ignored, unknown relation labels remain conservatively classified as
  `other`, and linked anime retain kind, status, episode count, artwork, dates, and strong IDs.
- The repository API exposes `GET /media/related`, and the typed SDK exposes
  `getRelatedMedia()`. The additive REST/OpenAPI contract version is now `0.16.0`.

## 1.7.0 - 2026-09-19

### Added

- Availability queries can now resolve external IDs required by an otherwise incompatible
  streaming provider through the configured metadata providers. Resolution uses the existing
  title, type, year, and IDs, accepts only one confirmed value per missing namespace, and refuses
  conflicting identities. This lets anime-native AniList, Shikimori, or MyAnimeList references
  reach Kinopoisk-keyed season catalogs without claiming that the streaming source directly
  understands those identifiers.

### Changed

- Both final and progressive availability perform the same best-effort identity enrichment before
  streaming-provider selection. Metadata failure leaves already compatible streaming providers
  usable, and cancellation still stops the complete operation.

## 1.6.0 - 2026-09-09

### Added

- Search now supports bounded `offset` pagination over a stable provider prefix. The public
  `offset + limit` window is capped at 250 results and is available through Core, the HTTP API,
  and the SDK.

### Fixed

- Cinemeta filter discovery continues past a short non-empty catalog page, while retaining the
  five-page upstream bound and the existing one-page behavior for ordinary title search.
- AniList and Shikimori filter discovery can fill multi-page search windows. Shikimori genre
  resolution accepts the current `entry_type: "Anime"` response shape as well as the legacy shape.

### Changed

- The additive REST/OpenAPI contract version is now `0.15.0` for search pagination.

## 1.5.0 - 2026-09-09

### Added

- Search now supports title-independent catalog discovery by exact `year`, `genre`, and
  `minimumRating` on a normalized 0–10 scale. Filters combine with AND and are available through
  Core, the HTTP API, and the SDK.
- Cinemeta now provides filtered movie and series discovery, following bounded catalog pages until
  the requested matches are filled or its source catalog ends. AniList and Shikimori provide
  filtered anime discovery. Provider capabilities expose supported discovery filters explicitly.

### Changed

- The additive REST/OpenAPI contract version is now `0.14.0` for catalog filter parameters.

## 1.4.0 - 2026-09-01

### Added

- Core now exposes transport-neutral progressive availability snapshots through an optional
  streaming-provider `AsyncIterable` contract and `MediaEngine.getAvailabilityProgressively()`.
  Existing Promise-based `getAvailability()` behavior remains unchanged.
- VideoHUB publishes each playable translation as soon as its bounded lookup resolves, while
  retaining deterministic final ordering, partial success, cancellation, and explicit completion.
- VideoHUB now keeps separate bounded warm caches for playlists and still-valid signed video
  resolutions without stale delivery or extending link expiry.

## 1.3.0 - 2026-08-31

### Added

- AniList anime metadata now preserves `bannerImage` as normalized horizontal backdrop artwork in
  search results and details, while retaining existing poster and provider image collections.
- Anime availability can now expose a provider-neutral season catalog. VideoHUB builds it from one
  bounded playlist request without resolving every episode stream, preserving seasonal and absolute
  episode numbers and season-zero specials.

### Changed

- The additive REST/OpenAPI contract version is now `0.13.0` for normalized anime season catalogs.

## 1.2.0 - 2026-08-30

### Added

- VideoHUB streaming now supports exact anime episodes when a Kinopoisk ID is available. Absolute
  episode numbers are deterministically mapped across the provider's ordered season/episode
  catalog, while output preserves both absolute and seasonal episode references.

### Changed

- VideoHUB's bounded per-video lookup window now defaults to 15 seconds within the repository
  API's existing 20-second provider ceiling, reducing false misses during intermittent upstream
  connection delays.

## 1.1.0 - 2026-08-23

### Added

- Added an opt-in `filmixStreamingProvider()` for Filmix title/year lookup, exact series episode
  mapping, translations, guest 480p MP4, and user-token 720p MP4. HTTPS authentication remains the
  default; an explicit local-only insecure-HTTP override supports the current app endpoint while
  warning that the token is transmitted without TLS. Known copyright/service placeholder videos are
  filtered. The repository API can enable it with `MEDIA_ENGINE_FILMIX_STREAMING_ENABLED=true`;
  existing streaming defaults stay unchanged.
- Added an opt-in `veoVeoStreamingProvider()` that uses DDBB only to resolve a Kinopoisk/IMDb item
  to a public VeoVeo content ID, discards the iframe token, and returns bounded direct signed HTTPS
  HLS for movies or series episodes. The repository API can enable it with
  `MEDIA_ENGINE_VEOVEO_STREAMING_ENABLED=true`.
- Added an opt-in `videoHubStreamingProvider()` for public Kinopoisk-ID lookup and bounded direct
  signed MP4 qualities for movies or exact series episodes. The repository API can enable it with
  `MEDIA_ENGINE_VIDEOHUB_STREAMING_ENABLED=true`; existing defaults remain unchanged.
- Added an opt-in `rutubeStreamingProvider()` for bounded exact title/year movie lookup and the
  official public Rutube embed player. It uses no account or token and intentionally does not
  extract or proxy direct Rutube media; enable it with `MEDIA_ENGINE_RUTUBE_STREAMING_ENABLED=true`.

### Changed

- Release checks now invoke Jest and recursive pnpm packing portably on Windows as well as POSIX
  systems, without adding runtime dependencies.
- SQLite IMDb index durability sync now opens the writable temporary database with write access,
  avoiding Windows `EPERM` failures while retaining directory sync on supported platforms.
- Availability operations can carry a playback User-Agent for upstreams that bind signed media
  URLs to the requesting client. The repository HTTP API forwards and cache-partitions this value,
  fixing VideoHUB MP4 playback that previously returned HTTP 400 in browsers.
- Docker Compose now keeps workspace dependencies in a persistent Linux volume and runs a
  lockfile-aware bootstrap before the API. This avoids repeatedly loading the pnpm dependency tree
  through a Windows bind mount and gives cold TypeScript/Nest/Vite starts enough healthcheck time.

## 1.0.0 - 2026-08-02

### Release Notes

- This is the first stable release of the jointly versioned `@media-engine/core`,
  `@media-engine/providers`, and `@media-engine/sdk` packages. The private API and example
  applications remain at `0.0.0`; the independent REST/OpenAPI contract remains at `0.12.0`.
- The deterministic clean-install, package, test, architecture, Docker, TorrServer Range, and
  Firefox playback checkpoints are complete. The latest scheduled 17-case live metadata checkpoint
  found every expected identity with zero contract regressions, but reported 15 classified
  upstream-degraded warnings, above the fixed budget of four, after Wikidata, Cinemeta, and
  Shikimori timeouts. The warning budget remains unchanged and the exception is recorded rather
  than presented as a healthy upstream run.
- Public package consumers should use namespaced external IDs for details lookup. The ambiguous
  plain `DetailsQuery.id` input is deprecated and rejected by the repository API; use `ids` or a
  shortcut such as `imdb`, `tmdb`, or `kinopoisk`.

### Added

- Added a bilingual beginner quick start for the smallest browser-to-Media-Engine application. It
  creates a NestJS backend that owns one long-lived engine and a Vite frontend that talks only to
  that backend through the SDK; the copy-paste flow is verified against fresh scaffolds and the
  published packages.
- Added a deterministic native-Firefox original-torrent acceptance smoke. An in-memory browser-made
  VP8/Opus fixture passes through a local tracker, peer, pinned TorrServer, protected Range gateway,
  and native `<video>`; the gate verifies playback, decoded video, audio-track presence, seeking,
  one-file and multi-file torrents, extension-independent bytes, honest non-media rejection,
  cancellation, and complete cleanup
  without probing, conversion, generated HLS, public swarms, or stored media fixtures.
- Added structured, redacted original-torrent runtime/session/stream observability for operation and
  metadata latency, upstream header wait, first body byte, exact Range position, cancellation,
  active sessions/streams, shared references, and cleanup. Deterministic outage coverage now spans
  recovery, health, add, metadata, lease validation, target resolution, cold headers, and stalled
  bodies; a repeated shared-session soak verifies complete record, reference, and torrent cleanup.
- Added deterministic TorrServer ownership and restart recovery for original-file sessions. Each
  deployment marks only entries it creates, borrows pre-existing entries without deleting them,
  removes its stale owned entries at startup, and validates a timestamped ownership lease before
  selection and every stream access. Runtime replacement now retires stale capabilities with a
  typed error, while an incompatible pinned TorrServer version prevents startup.
- Added independent bounded capacities for original-torrent session creation and active original
  streams, with typed overload responses that do not retire healthy capabilities. A separate
  process-local per-client fixed-window budget applies only to exact session creation requests, so
  status, file selection, and Stop remain available under creation pressure.
- Added optional torrent provider catalog metadata with a stable display name, regional or
  international scope, and optional locale, plus candidate-level upstream catalog attribution.
  The example loads this safe metadata through the SDK and groups releases into Russian-language,
  international, and fallback catalogs while preserving exact provider/candidate identity.
- Added the example's original-torrent discovery and single-route browser player. Public candidate
  discovery uses the SDK; exact create/status/select/stop calls pass through a bounded same-origin
  BFF with a server-only bearer token. The UI preserves provider/release/file identity, offers every
  server-reported regular file without extension filtering, separates metadata wait from first-piece
  buffering, maps healthy native decode rejection to `client_format_unsupported`, and cleans up on
  Stop, release switch, component removal, and page close. Playback remains one native `<video>`
  over original bytes with no probing, remux, transcode, HLS, or fallback.
- Added a protected original-file `GET`/`HEAD` gateway backed by expiring high-entropy session
  capabilities. It implements strict closed/open/suffix byte ranges, exact `200`/`206`/`416`
  metadata validation, safe header allowlists, backpressure, disconnect propagation, bounded cold
  headers and body inactivity, pre-header retry, and immediate invalidation on terminal lifecycle
  events. A deterministic local BitTorrent peer smoke verifies exact start/middle/end bytes through
  the pinned TorrServer runtime without relying on public swarms.
- Added app-specific original-torrent session routes that resolve only exact server-known provider
  observations, coalesce shared info hashes, offer all non-padding files without extension
  filtering, validate server-offered numeric file IDs, and clean up on stop, expiry, cancellation,
  or API shutdown. Ready sessions expose only the protected application stream capability.
- Added a new private original-torrent runtime module and a default Compose TorrServer service.
  The pinned non-published service has no host port; its bounded adapter verifies the
  exact runtime version and supports hash-bound magnet or resolved torrent-byte add, metadata/file
  listing, exact internal file targets, and cleanup. The adapter itself remains private; the
  application-owned gateway is the only byte-stream route.
- Rebuilt the repository Nest API torrent-discovery bridge as an isolated, discovery-only module.
  `GET /media/torrents` now provides bounded DTO parsing, cancellation, typed HTTP errors, rate
  limiting, and OpenAPI documentation; `GET /providers/torrent` reports safe provider metadata.
  YTS, JacRed, Bitsearch, and Magnetz remain explicit environment opt-ins, and no torrent runtime,
  file selection, stream proxy, or playback behavior is included.
- Added an explicit opt-in `magnetzTorrentProvider()` for strict international movie, TV, and anime magnet meta-search through the documented no-auth API. It uses one bounded search request without detail fan-out, revalidates title/year/season/episode identity and magnet hashes, normalizes release and peer metadata, and spaces request starts after observed burst rate limits. It remains outside API defaults pending the multi-source reliability checkpoint.
- Added an explicit opt-in `bitsearchTorrentProvider()` for broad international movie, TV, and anime magnet discovery through the documented no-key public API. It bounds the search contract, handles the small anonymous daily quota, revalidates exact title/year/type/season/episode identity, deduplicates strict info hashes, and normalizes release and peer metadata. It remains outside API defaults pending the multi-source reliability checkpoint.
- Added an explicit opt-in `jacRedTorrentProvider()` for exact title/year Russian and multilingual movie, series-season, and anime magnet discovery. It pins the observed no-key public route behind configurable base/path options, strictly bounds nullable JSON, revalidates title/year/type/season identity, deduplicates validated info hashes, and normalizes release and peer metadata without guessing exact episodes. It remains outside API defaults pending the multi-source reliability checkpoint.
- Added an explicit opt-in `ytsTorrentProvider()` with no-key exact IMDb or exact title/year movie lookup, strict bounded JSON parsing, hash-bound YTS torrent-file handoffs with magnet fallback, normalized quality/release metadata, and honest peer availability. It remains outside API defaults pending the multi-source reliability checkpoint.
- Added a separate normalized torrent-discovery contract across core and SDK. It defines provider capabilities, typed candidates and handoff data, attribution, bounded orchestration, cancellation, caching, health telemetry, and partial failures without bundling a torrent source, client, player, proxy, storage, or transcoder.
- Added an explicit opt-in `ddbbStreamingProvider()` with no-token Kinopoisk/IMDb lookup, diversity-first embed mapping, strict nullable response parsing, bounded live validation, and no unsupported exact-episode claim. It is exported from `@media-engine/providers` but remains outside API defaults pending reliability review.
- Added an explicit opt-in `aniLibertyStreamingProvider()` with no-token exact title/year identity, bounded episode mapping, direct 480p/720p/1080p HLS options, normalized release block states, and no ambiguous season/episode guesses. It remains outside API defaults pending the source reliability checkpoint.

### Changed

- Package-level live-provider smoke commands now use a read-only Core/Providers build-inventory
  preflight. They no longer delete or rewrite package outputs, or rebuild the bind-mounted API and
  example applications, while a Compose development stack is running; the full repository build
  and release gates remain hermetic and must run separately from that watcher.
- Completed a behavior-preserving code and architecture audit. Internal type-only dependency cycles
  were removed, API media query keys and bounds now have one application-owned vocabulary, repeated
  HTTP error and text-validation primitives are shared, provider gates use one abortable delay, and
  exact TorrServer response validation is separated from stream lifecycle and body orchestration.
  The final scan found no dead production modules and retained large coordinators whose remaining
  state and sequencing are cohesive; public package and REST/OpenAPI contracts are unchanged.
- Torrent discovery now accepts bounded `alternativeTitles`. The example sends merged localized
  aliases with the canonical title, allowing the Russian JacRed catalog and international catalogs
  to resolve the same media card without making the user's search language choose one catalog.
  Series torrent discovery no longer forces season/episode input, so full-season and multi-episode
  releases remain visible and their exact files are selected after metadata arrives.
- Increased the bounded default original-torrent session lifetime from 30 minutes to six hours so
  full-length movies do not expire during ordinary browser playback. Explicit Stop, release switch,
  page close, expiry, and API shutdown retain the existing cleanup behavior.
- JacRed now retains its bounded upstream tracker identifier and maps known labels such as BitRu,
  RuTracker, RuTor, Kinozal, NNM-Club, and Knaben instead of presenting every result only as a
  generic JacRed observation. This attribution does not claim an actual release audio language.
- DDBB now exposes one main Alloha option because translation switching is available inside that
  player. It no longer creates a separate application option for every Alloha voiceover; when the
  main iframe is absent, at most one safe translation URL is used as the player entry point.
- The default `docker compose up -d` stack now starts the pinned, non-published TorrServer runtime
  together with the API and example; a separate Compose profile is no longer required. TorrServer
  retains a private API control network and receives a dedicated outbound network so public
  trackers, DHT, and peers remain reachable.
- Removed the repository app/runtime torrent implementation from `apps/api`, `apps/example`,
  Compose, `.env.example`, smoke scripts, OpenAPI, and app tests. Public package torrent discovery
  contracts and provider implementations remain for a later minimal original-stream rebuild.

- Added a repeatable combined torrent-source smoke gate and completed the YTS/JacRed/Bitsearch/Magnetz reliability and info-hash-overlap checkpoint. All four adapters remain explicit opt-ins, repository API defaults stay empty because anonymous quotas and timeout tails require application-owned budgets, and matching hashes from different providers retain separate peer/source observations instead of losing provenance through cross-provider collapse.
- The repository API now enables the bounded DDBB and AniLiberty streaming providers by default after repeated reliability, missing-result, diversity, timeout, and direct-HLS checks. Direct package consumers still configure their own provider list.
- Details lookup now requires a namespaced external ID. The ambiguous `DetailsQuery.id` field is deprecated, and id-only core/API/SDK requests return `INVALID_QUERY` or HTTP 400 instead of a cacheable successful null response.
- Search provider metadata now distinguishes primary, retry, fallback, ID-enrichment, and poster-enrichment phases. Mandatory retryable fallback degradation remains cache-safe, while optional enrichment failures return bounded warnings and debug counters without discarding base results.
- Shared provider HTTP errors retain their response status through `getProviderHttpStatus`, allowing adapters to distinguish confirmed absence from other non-retryable responses.
- Provider JSON and FlixHQ HTML responses are read through a streaming byte limit instead of being fully buffered first. Oversized bodies now fail with `PROVIDER_RESPONSE_TOO_LARGE`, distinct from invalid JSON, and `fetchJson` accepts a bounded `maxResponseBytes` override.
- FlixHQ navigation is confined to its configured origin with manual bounded redirects. Server-side player and subtitle checks now reject private/reserved literal or DNS targets, mixed public/private answers, and unsafe redirect hops while pinning each connection to its validated address.
- Built-in provider artwork, player, subtitle, and related output URLs now share an HTTP(S)-only policy that rejects credentials, raw control characters, and literal local/private/reserved targets without removing valid CDN query parameters or signatures. The example keeps external links as the default and loads sandboxed embeds only after explicit user action with an origin-only referrer.
- Search, details, and availability queries now use one canonical validated shape for provider selection, cache, and in-flight keys. External-ID shortcuts collapse into trimmed `ids`, language and provider filters are normalized, known ID formats and field lengths are bounded, and `limit: 0` returns without provider or cache work. `MemoryCache` now rejects non-finite, fractional, negative, or unsafe-integer TTL values; omitted TTL remains the documented no-expiry mode.
- Public engine operations now accept an optional abort signal with subscriber-aware request coalescing. Cancelling one caller leaves shared work available to others; cancelling the last subscriber aborts provider work, removes queued calls, prevents cache writes, and is not recorded as an upstream circuit failure. Nest media endpoints connect HTTP disconnects to this lifecycle.
- Search ID and poster enrichment now use one top-N planner with a six-call global budget, a two-call per-provider budget, and a 1.5-second wall-time boundary. Matching ID-search results and cached or in-flight details are reused instead of starting duplicate poster lookups.
- Metadata providers can declare primary or fallback title discovery and can opt out of best-effort search-card enrichment. The engine broadens supported typos through primary sources first, then invokes fallback sources only for empty or conflicting exact-title candidates; direct external-ID lookup remains immediate across all compatible providers. Built-in Wikidata now uses the fallback role without allowing short optional enrichment calls to consume its circuit and timeout capacity.
- The first healthy search discovery with a strong top identity now retains a separate bounded 30-minute snapshot across equivalent limits. It keeps later cache misses stable across successful upstream drift and retryable partial degradation without refreshing the window, promoting weak ID-less results, hiding current provider failures, caching degraded responses, or merging conflicting strong IDs.
- Mandatory search discovery and eligible snapshot recovery now freeze result identities, scores, and order before optional ID/details/poster enrichment. Enrichment only augments matching cards with presentation data, non-conflicting IDs, and source attribution; it cannot introduce or rerank identities, and conflicting added IDs retain the discovery value with a warning.
- Mandatory title discovery now broadens supported multi-word typos despite weak fuzzy noise and invokes fallback identity sources for multi-word queries without an exact match. Ranking prefers closer token-length matches, broadly reusable external IDs, and audience-backed ratings before the identity order is frozen.
- Built-in debug search results now expose the exact ranking formula, match strength, title match, normalized factor weights/contributions, and score/diversity/final positions. A bounded top-10 diversity pass keeps the first result and every score unchanged while interleaving only similarly ranked candidates after two results from the same normalized title and media type.
- Added TVmaze as a no-token, fallback-only series identity provider. It returns only IMDb-backed candidates, performs at most one AKA lookup when the top result needs cross-script confirmation, stays out of optional card enrichment, and preserves TVmaze source links for CC BY-SA attribution.
- KinoBD streaming now shares one bounded child-request/deadline budget across an availability operation and validates players through a configurable worker pool. Numeric search, player, concurrency, request, and timeout options have explicit upper bounds, while additive player-audit metrics report validation and budget outcomes.
- Wikidata fallback discovery now filters clearly unrelated search summaries before loading at most three candidates, retrieves only the normalized identity fields through a 256 KiB selected-property query, and keeps entity/IMDb mappings in a bounded six-hour LRU cache. Cache TTL, size, and candidate count remain explicitly bounded provider options.
- The local IMDb dataset provider now separates its backward-compatible in-memory TSV adapter from an exported synchronous/asynchronous storage contract, allowing applications to supply a persistent indexed backend without adding a database dependency for every package user. A reproducible 100k/1m benchmark records the linear adapter baseline and persisted-backend acceptance thresholds.
- Added an optional persisted IMDb SQLite/FTS backend with streaming plain/gzip TSV import, a versioned validated schema, compacted same-directory atomic publication, read-only indexed ID/title lookup, and cancellation that preserves the previous index. SQLite is loaded lazily only for these functions, so the package and in-memory adapter retain their Node.js 20 baseline while the persisted path requires built-in `node:sqlite` from Node.js 22.13 or newer.
- Public package builds now clean their own output before emit and verify source/output plus dry-pack inventories, preventing deleted modules and test artifacts from surviving into a release. Release checks keep the three package manifests, runtime versions, changelog, internal dependencies, and User-Agent release metadata consistent while treating the REST/OpenAPI contract version independently.
- Local release checks now include check-only lint, deterministic thresholded coverage, API e2e tests, version consistency, and dry-pack verification while reusing one clean build. Node package tests are selected from the current source inventory, and API bootstrap, environment, health, and OpenAPI behavior have focused unit coverage.
- Push and pull-request CI now runs frozen-lockfile deterministic gates on current LTS/project Node versions and public-package compatibility on Node.js 20. Live network smoke is isolated to scheduled/manual runs with machine-readable HEALTHY, UPSTREAM_DEGRADED, BUDGET_EXCEEDED, and CONTRACT_REGRESSION results; `--strict` now truly rejects warnings and `--max-warnings` provides an explicit outage budget.

### Fixed

- The example omits redundant `(1)` suffixes from single online-player choices. Explicit torrent
  Stop now detaches native media before revoking its capability and ignores the expected media error
  race, instead of showing a false `torrent_stream_failed` notice after successful cleanup.
- A stopped or unreachable TorrServer during session preparation or lease validation now remains
  `torrserver_unavailable` instead of being misclassified as missing torrent pieces. Capability
  access reports the transient runtime outage as HTTP 503, and no fallback route is attempted.
- Protected original-file responses now override the API-wide same-origin resource policy with a
  capability-route-specific cross-origin media policy. This lets the separately served example
  `<video>` consume valid MP4 ranges without weakening security headers on other API routes. The
  example also removes the ambiguous hard-coded `1×` torrent-player badge.
- DDBB options beyond the bounded live-validation limit are now reported as `unknown` instead of inheriting an unverified `available` status. The example groups episodes, player families, translations, and qualities, exposes direct stream links, and sends an origin-only referrer required by otherwise valid Alloha embeds.
- Cinemeta untyped IMDb details lookups no longer turn movie/series branch outages into cacheable successful null responses.
- AniList HTTP-200 GraphQL rate-limit and server errors now remain retryable provider failures, while validation errors and malformed payloads receive non-retryable typed categories.
- Streaming providers that resolve `null` now count as successful no-result responses, so a separate provider failure no longer causes a false all-failed error.
- Player validation removes options only after 404/410 or a stable deletion marker. Transient HTTP, network, and timeout failures keep the discovered option as `unknown`, add a bounded warning, and prevent normal availability caching until validation recovers.
- Example embed sandboxing now preserves the third-party player origin after explicit iframe opt-in, avoiding `Origin: null` CORS failures in players that load their own resources.
- Provider retry-budget coverage no longer depends on real-time 25–50 ms scheduling; an injected deterministic scheduler verifies the same total timeout contract without load-sensitive flakes.

## 0.1.1 - 2026-07-18

### Added

- Process-local provider health telemetry, per-provider circuit breaking with recovery probes, bounded provider concurrency, and provider-specific timeout budgets.
- Optional stale metadata cache retention for retryable upstream outages. Availability links remain fresh-only.
- Adaptive HTTP retry delays with jitter, `Retry-After` support, and shared per-provider rate-limit cooldowns.
- English and Russian package documentation covering the current engine, provider, SDK, API, and Docker workflows.

### Changed

- Identical in-flight search, details, and availability requests are coalesced while preserving isolated response objects for each caller.
- Search performs fewer poster-enrichment requests, keeps canonical search/details posters consistent, and applies bounded provider work throughout fallback and enrichment paths.
- Engine, merge, KinoBD streaming, and example-app internals were split into responsibility-focused modules without changing package entrypoints.
- Cache ownership and provider cancellation boundaries were hardened; numeric provider options are validated and direct streaming cache lifetimes respect advertised expiration.

### Fixed

- Partial search, details, and availability responses containing retryable provider failures are no longer stored as complete cache entries; a repeated request can recover missing metadata or players.
- Provider-specific streaming timeouts are no longer silently capped by a shorter global default.
- English details titles prefer independently corroborated localized values, fixing mixed-ID results such as Death Note.
- Provider failures now retain bounded timeout, rate-limit, unavailable, and other diagnostic counters.

### Performance

- Cold representative searches reduced upstream request amplification by up to roughly half while keeping per-provider concurrency at or below the configured limit.
- The final `0.1.1` strict title matrix passed all 17 canonical English, Russian, typo, and anime cases with no warnings or deterministic failures, compared with 3 passes and 14 upstream warnings before the performance work.

### Public API

- No existing package exports or method signatures were removed.
- `MediaEngineOptions` gained optional circuit-breaker and provider-concurrency tuning, and `MediaEngine` gained `getProviderHealth()`.
- The cache contract gained optional stale-read support, response metadata gained an optional stale marker, and metadata providers gained an optional poster-consistency capability flag.
- Provider HTTP utilities gained bounded retry tuning and the exported `ProviderRateLimitGate`; SDK health responses now expose provider health data.

## 0.1.0 - 2026-07-13

### Added

- `@media-engine/core` with media data types, provider contracts, registry, engine search/details orchestration, merge strategy, error model, memory cache, streaming contract types, and testing utilities.
- `@media-engine/providers` with shared HTTP utilities; KinoBD, Cinemeta, Shikimori, AniList, Wikidata, and local IMDb dataset metadata providers; plus KinoBD/ReYohoho-style, FlixHQ, and experimental streaming providers.
- `@media-engine/api` NestJS REST API with health, providers, streaming providers, search, details, availability, and Swagger/OpenAPI endpoints.
- `@media-engine/example` React app that calls the API through `@media-engine/sdk` and demonstrates search, details, availability, provider failures, grouped player options, and embed preview/open flows.
- `@media-engine/sdk` with typed search, details, availability, providers, streaming providers, health, and API error handling.
- Development Docker Compose stand for the API and React example app.
- Live provider, search-quality, latency, availability, and source-filter smoke scripts plus npm package dry-run checks.
- FlixHQ international movie and requested-episode discovery with bounded embed validation and normalized public subtitle tracks.

### Release Notes

- This is the first `0.1.0` pre-release candidate for the three public npm packages.
- Live no-token metadata and player providers are best-effort integrations over third-party sources. They should be described honestly in release notes and guarded by smoke checks.
- Streaming providers expose normalized player access metadata; Media Engine does not host video or guarantee third-party availability.
- Removed token-based TMDB and direct Kodik API providers. TMDB IDs may still appear when returned by no-token upstream metadata sources, and Kodik may still be one player discovered through KinoBD.
