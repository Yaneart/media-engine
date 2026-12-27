import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { mock } from "node:test";
import { setImmediate } from "node:timers/promises";
import {
  IdentityResolver,
  MediaEngine,
  MEDIA_ENGINE_CORE_VERSION,
  mapAnimeReleasesToCanonicalSeasons,
} from "../packages/core/dist/index.js";
import { aniListIdentitySource, shikimoriProvider } from "../packages/providers/dist/index.js";
import { MEDIA_ENGINE_PROVIDERS_VERSION } from "../packages/providers/dist/package-version.js";

const start = Date.parse("2026-01-01T00:00:00Z");
mock.timers.enable({ apis: ["Date"], now: start });
const calls = [];
const anime = {
  id: 101,
  name: "Orbit",
  russian: "Орбита",
  kind: "tv",
  episodes: 12,
  aired_on: "2025-01-01",
};
const responses = {
  "graphql.anilist.co/": { data: { Media: { id: 202, idMal: 101 } } },
  "shikimori.one/api/animes": [anime],
  "shikimori.one/api/graphql": {
    data: { animes: [{ id: "101", description: "Orbit", genres: [] }] },
  },
  "shikimori.one/api/animes/101": anime,
  "shikimori.one/api/animes/101/roles": [],
  "shikimori.one/api/animes/101/screenshots": [],
  "shikimori.one/api/animes/101/related": [
    { relation: "Sequel", anime: { ...anime, id: 102, name: "Orbit II", russian: "Орбита II" } },
  ],
};
async function fetch(input, init) {
  const url = new URL(input);
  const route = url.host + url.pathname;
  calls.push({
    route,
    params: url.search,
    method: init?.method ?? "GET",
    body: init?.body && JSON.parse(init.body),
  });
  assert.ok(Object.hasOwn(responses, route), route);
  return Response.json(responses[route]);
}
const resolver = new IdentityResolver([aniListIdentitySource({ fetch })]);
const engine = new MediaEngine({ providers: [shikimoriProvider({ fetch })] });
const details = { type: "anime", language: "ru", ids: { shikimori: "101" } };
const operations = [];
for (const [operation, input] of [
  ["resolve", ["anime", { aniList: "202" }]],
  ["search", { type: "anime", language: "ru", title: "Orbit" }],
  ["getDetails", details],
  ["getRelatedMedia", { ...details, limit: 100 }],
  [
    "mapAnimeReleasesToCanonicalSeasons",
    [
      [6, 6, 12],
      [12, 12],
    ],
  ],
]) {
  const result =
    operation === "resolve"
      ? await resolver.resolve(...input)
      : operation === "mapAnimeReleasesToCanonicalSeasons"
        ? mapAnimeReleasesToCanonicalSeasons(...input)
        : await engine[operation](input);
  operations.push({ operation, input, calls: calls.splice(0), result });
}

async function availability(operation, order) {
  mock.timers.setTime(start);
  const input = { type: "anime", title: "Orbit" };
  const events = [];
  const streamingProviders = ["embed", "failed", "direct"].map((name) => ({
    name,
    kind: "streaming",
    capabilities: {
      mediaTypes: ["anime"],
      lookup: { byTitle: true, byExternalIds: [], byEpisode: false },
      features: [name === "direct" ? "mp4" : "embed"],
    },
    async getAvailability(query) {
      events.push({ call: name, query });
      // Yield whole event loop turns so that each earlier snapshot is consumed.
      const turn = order.indexOf(name) + 1;
      for (let i = 0; i < turn; i++) await setImmediate();
      mock.timers.setTime(start + turn * 10);
      events.push({ finished: name, ms: Date.now() - start });
      if (name === "failed") throw new Error("Offline fixture");
      return {
        query,
        item: query,
        options: [
          {
            id: name,
            provider: name,
            availability: "available",
            player: { kind: name === "direct" ? "mp4" : "embed", label: name },
            access: { url: "https://example.test/" + name },
          },
        ],
        episodes: [],
        sourceProviders: [{ provider: name }],
        checkedAt: new Date().toISOString(),
      };
    },
  }));
  const sdk = new MediaEngine({ streamingProviders });
  const snapshots = [];
  let result;
  if (operation === "getAvailability") result = await sdk.getAvailability(input);
  else {
    for await (const frame of sdk.getAvailabilityProgressively(input))
      snapshots.push(structuredClone(frame));
    result = snapshots.pop();
    assert.equal(result.state, "complete");
  }
  assert.deepEqual(
    events.filter((e) => e.finished).map((e) => e.finished),
    order,
  );
  return { operation, input, order, events, snapshots, result };
}
for (const order of [
  ["direct", "failed", "embed"],
  ["embed", "failed", "direct"],
]) {
  for (const operation of ["getAvailability", "getAvailabilityProgressively"])
    operations.push(await availability(operation, order));
}
for (const { route } of operations.flatMap((op) => op.calls ?? []))
  assert.ok(Object.hasOwn(responses, route), route);
const report = {
  revision: "a57a291",
  core: MEDIA_ENGINE_CORE_VERSION,
  providers: MEDIA_ENGINE_PROVIDERS_VERSION,
  clock: new Date(start).toISOString(),
  responses,
  operations,
};
const json = JSON.stringify(report, null, 2) + "\n";
if (process.argv[2] === "--print") process.stdout.write(json);
else {
  const file = process.argv[2] ?? new URL("../docs/rust-baseline.json", import.meta.url);
  assert.deepEqual(JSON.parse(json), JSON.parse(await readFile(file, "utf8")));
  console.log("ME01 TypeScript baseline matches");
}
