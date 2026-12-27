// Offline SDK reference. Real timers for playback, logical time for TTL and recovery.
import assert from "node:assert/strict";
import { setTimeout as sleep } from "node:timers/promises";
import { MediaEngine, MemoryCache } from "../packages/core/dist/index.js";
import {
  shikimoriProvider,
  tmdbOfficialProvider,
  collapsStreamingProvider,
  videoHubStreamingProvider,
} from "../packages/providers/dist/index.js";

const cache = () =>
  new MemoryCache({ defaultTtlMs: 300000, defaultStaleTtlMs: 1800000, maxEntries: 500 });
const query = { type: "movie", title: "Orbit", year: 2025, ids: { kinopoisk: "43" } };
const embed = {
  results: [
    { id: 42, kinopoisk_id: "43", type: "film", name: "Orbit", iframe_url: "//player.test/watch" },
  ],
};
const playlist = { isSerial: false, items: [{ vkId: 1 }] };
const video = { sources: { mpegHighUrl: "https://cdn.test/1.mp4" } };
if (process.argv.includes("--metrics")) {
  let requests = 0;
  const create = () =>
    new MediaEngine({
      cache: cache(),
      streamingProviders: [
        collapsStreamingProvider({
          apiKey: "fixture",
          fetch: async () => {
            requests++;
            await sleep(10);
            return Response.json(embed);
          },
        }),
        videoHubStreamingProvider({
          fetch: async (url) => {
            requests++;
            if (String(url).includes("/video/")) return Response.json(video);
            await sleep(30);
            return Response.json(playlist);
          },
        }),
      ],
    });
  const samples = [];
  for (let i = 0; i < 11; i++) {
    const sdk = create();
    const start = performance.now();
    let first, complete;
    for await (const frame of sdk.getAvailabilityProgressively(query)) {
      if (frame.availability?.options.length) first ??= performance.now() - start;
      if (frame.state === "complete") complete = performance.now() - start;
    }
    assert.ok(complete >= first);
    if (i) samples.push([first, complete]);
  }
  assert.equal(requests, 33);
  const median = (k) =>
    samples
      .map((s) => s[k])
      .sort((a, b) => a - b)
      .slice(4, 6)
      .reduce((a, b) => (a + b) / 2);
  const metrics = { first: median(0), complete: median(1), rssKiB: process.resourceUsage().maxRSS };
  console.log(JSON.stringify({ metrics, query, embed, playlist, video }));
} else {
  for (const between of [false, true]) {
    const controller = new AbortController();
    let active = 0,
      started = 0;
    const blocked = async (_, init) => {
      active++;
      started++;
      if (!between && started === 2) queueMicrotask(() => controller.abort());
      try {
        await sleep(10000, null, { signal: init.signal });
        throw Error("abort was ignored");
      } finally {
        active--;
      }
    };
    const client = new MediaEngine({
      streamingProviders: [
        collapsStreamingProvider({
          apiKey: "fixture",
          fetch: between ? async () => Response.json(embed) : blocked,
        }),
        videoHubStreamingProvider({ fetch: blocked }),
      ],
    });
    const stream = client.getAvailabilityProgressively(query, { signal: controller.signal });
    if (between) {
      const first = await stream.next();
      assert.equal(first.value.state, "pending");
      controller.abort();
    }
    await assert.rejects(stream.next(), (e) => e === controller.signal.reason);
    assert.equal(active, 0);
    assert.equal(started, between ? 1 : 2);
  }
  let now = 1700000000000;
  Date.now = () => now;
  let calls = 0,
    status = 200;
  const related = { type: "anime", language: "ru", ids: { shikimori: "101" }, limit: 100 };
  const engine = new MediaEngine({
    cache: cache(),
    circuitBreaker: { recoveryTimeoutMs: 10000 },
    providerTimeouts: { shikimori: 5000 },
    providers: [
      shikimoriProvider({
        fetch: async (_, init) => {
          calls++;
          if (!status)
            return new Promise((_, reject) =>
              init.signal.addEventListener("abort", () => reject(init.signal.reason), {
                once: true,
              }),
            );
          return Response.json([{ relation: "Sequel", anime: { id: 102, name: "Next" } }], {
            status,
          });
        },
      }),
    ],
  });
  const trace = [];
  async function read() {
    try {
      const { meta, relations } = await engine.getRelatedMedia(related);
      trace.push([
        calls,
        meta.cached,
        !!meta.stale,
        meta.providers.failed[0]?.code ?? null,
        relations.length,
      ]);
    } catch (e) {
      trace.push([calls, e.cause.failed[0].code]);
    }
  }
  await Promise.all([read(), read()]);
  await read();
  now += 300000;
  status = 503;
  await read();
  status = 401;
  await read();
  now += 1800000;
  status = 0;
  await read();
  status = 503;
  await read();
  await read();
  status = 200;
  await read();
  now += 9999;
  await read();
  now++;
  await read();
  await read();
  let attempts = 0;
  const movie = {
    id: 10,
    title: "Orbit",
    overview: "Описание",
    release_date: "2025-01-01",
    poster_path: "/p.jpg",
    backdrop_path: "/b.jpg",
    vote_average: 8,
    vote_count: 15000,
    external_ids: { imdb_id: "tt1234567" },
    genres: [{ id: 18, name: "Драма" }],
  };
  const primary = new MediaEngine({
    cache: cache(),
    providers: [
      tmdbOfficialProvider({
        apiKey: "fixture",
        fetch: async () => Response.json(movie, { status: ++attempts === 1 ? 503 : 200 }),
      }),
    ],
  });
  const details = await primary.getDetails({ type: "movie", language: "ru", ids: { tmdb: "10" } });
  const retry = [
    attempts,
    details.details?.title,
    details.meta.providers.failed.map((e) => e.code),
  ];
  console.log(JSON.stringify({ trace, retry, movie }));
}
