import assert from "node:assert/strict";
import {
  allohaStreamingProvider,
  collapsStreamingProvider,
  mirageStreamingProvider,
  veoVeoEmbedProvider,
  veoVeoStreamingProvider,
} from "../packages/providers/dist/index.js";

const key = "fixture-public-token";
const nowMs = 1700000000000;
const ids = { kinopoisk: "43", imdb: "tt1234567" };
const movie = { type: "movie", ids, title: "Orbit", year: 2025 };
const series = { type: "series", ids };
const episode = { ...series, seasonNumber: 1, episodeNumber: 1 };
const anime = {
  ...episode,
  type: "anime",
  animeKind: "tv",
  ids: { ...ids, shikimori: "57" },
  seasonNumber: 2,
  absoluteEpisodeNumber: 3,
  animeReleaseEpisode: { releaseIndex: 1, releaseEpisodeNumber: 1, releaseEpisodeCounts: [2, 1] },
};
const iframe = "https://player.test/watch";
const voices = {
  3: { name: "Озвучка", iframe: iframe + "/3", quality: "HD" },
  12: { translation: "Субтитры", iframe: iframe + "/12" },
  13: { name: "Duplicate", iframe: iframe + "/3" },
  14: { name: "Unsafe", iframe: "https://localhost/private" },
};
const legacy = {
  category: 1,
  id_kp: 43,
  id_imdb: "1234567",
  name: "Орбита",
  token_movie: "id123",
  quality: "1080p",
  iframe: iframe + "?token=" + key,
  translation_iframe: voices,
};
const catalog = {
  ...legacy,
  category: 2,
  seasons: { 1: { episodes: { 1: { translation: voices } } } },
};
const film = {
  id: 42,
  kinopoisk_id: "43",
  imdb_id: "1234567",
  type: "film",
  name: "Orbit",
  iframe_url: "//player.test/watch",
  quality: "HD",
};
const season = {
  ...film,
  type: "series",
  seasons: [{ season: 1, episodes: [{ episode: 1, iframe_url: iframe + "/1" }] }],
};
const lookup = "window.MOVIE_ID = 32;";
const details = { id: 32, kinopoiskId: 43, imdbId: ids.imdb, contentType: { name: "Фильмы" } };
const manifest = {
  contentType: "application/vnd.apple.mpegurl; charset=UTF-8",
  url: "https://cdn.test/show.m3u8",
};
const row = {
  season: { order: 1 },
  order: 1,
  title: "Пилот",
  episodeVariants: [
    { title: "1080p", filepath: manifest.url },
    { title: "Dub", filepath: "https://cdn.test/dub.m3u8" },
    { title: "duplicate", filepath: manifest.url },
    { filepath: "http://cdn.test/embed" },
  ],
};
const probes = [manifest, { ...manifest, url: row.episodeVariants[1].filepath }, manifest];

export async function embedCases() {
  const cases = [];
  async function run(factory, query, responses, expectedCode, apiKey = key) {
    const requests = [];
    const provider = factory({
      apiKey,
      allowApiKeyInEmbedUrl: factory !== collapsStreamingProvider,
      now: () => nowMs,
      fetch: async (input) => {
        const body = responses[requests.length];
        requests.push(String(input));
        if (typeof body === "string") return new Response(body);
        if (typeof body?.contentType === "string")
          return Object.defineProperty(
            new Response(null, { headers: { "Content-Type": body.contentType } }),
            "url",
            { value: body.url },
          );
        return Response.json(body);
      },
    });
    const sample = { provider: provider.name, key: apiKey, query, responses, requests, nowMs };
    if (expectedCode) {
      await assert.rejects(provider.getAvailability(query, {}), { code: expectedCode });
      sample.expectedCode = expectedCode;
    } else {
      sample.expected = await provider.getAvailability(query, {});
    }
    assert.equal(requests.length, responses.length);
    cases.push(sample);
  }
  for (const factory of [allohaStreamingProvider, mirageStreamingProvider]) {
    await run(factory, movie, [{ status: "success", data: legacy }]);
    await run(factory, series, [{ status: "success", data: catalog }]);
    await run(factory, episode, [{ status: "success", data: catalog }]);
    await run(factory, anime, [{ status: "success", data: catalog }]);
    await run(factory, { ...movie, ids: { tmdb: "123" } }, [
      { status: "error", error_info: "not movie" },
    ]);
    await run(
      factory,
      movie,
      [{ status: "error", error_info: "token invalid" }],
      "PROVIDER_UNAUTHORIZED",
    );
  }
  await run(collapsStreamingProvider, movie, [{ results: [film, { ...film, id: 54 }] }]);
  await run(collapsStreamingProvider, { ...movie, ids: { imdb: ids.imdb } }, [{ results: [film] }]);
  await run(collapsStreamingProvider, episode, [{ results: [season] }]);
  await run(collapsStreamingProvider, { ...episode, episodeNumber: 0 }, []);
  await run(collapsStreamingProvider, anime, [{ results: [season] }]);
  await run(collapsStreamingProvider, movie, [{ results: [{ ...film, imdb_id: "1234577" }] }]);
  await run(
    collapsStreamingProvider,
    movie,
    [{ results: [{ ...film, iframe_url: iframe + "?token=" + key }] }],
    "PROVIDER_UNAUTHORIZED",
  );
  await run(veoVeoEmbedProvider, movie, [lookup, details]);
  await run(veoVeoEmbedProvider, series, [lookup, details]);
  await run(veoVeoEmbedProvider, episode, []);
  await run(veoVeoStreamingProvider, movie, [
    lookup,
    details,
    [{ ...row, season: { order: 0 }, order: 0 }],
    ...probes,
  ]);
  await run(veoVeoStreamingProvider, series, [lookup, details, [row]]);
  await run(veoVeoStreamingProvider, episode, [
    lookup,
    details,
    [{ ...row, episodeVariants: row.episodeVariants.slice(0, 1) }],
    { contentType: "text/html" },
    { ...manifest, url: "https://edge.test/show.m3u8?t=2" },
  ]);
  await run(veoVeoStreamingProvider, anime, [lookup, details, [row], ...probes]);
  await run(veoVeoStreamingProvider, anime, [lookup, details, [{ ...row, order: 2 }]]);
  await run(veoVeoStreamingProvider, episode, [lookup, { ...details, kinopoiskId: 44 }]);
  await run(
    veoVeoStreamingProvider,
    episode,
    [lookup + "window.MOVIE_ID = 33;"],
    "PROVIDER_INVALID_RESPONSE",
  );
  await run(
    collapsStreamingProvider,
    movie,
    [{ results: [{ ...film, iframe_url: iframe + "?token=%66ixture-public-token" }] }],
    "PROVIDER_UNAUTHORIZED",
  );
  await run(collapsStreamingProvider, movie, [
    { results: [{ ...film, iframe_url: iframe + "?token=%zz" }] },
  ]);
  await run(collapsStreamingProvider, movie, [{ results: [{ ...film, name: key }] }]);
  await run(
    collapsStreamingProvider,
    movie,
    [{ results: [{ ...film, quality: key }] }],
    "PROVIDER_INVALID_RESPONSE",
  );
  for (const factory of [
    allohaStreamingProvider,
    mirageStreamingProvider,
    collapsStreamingProvider,
    veoVeoEmbedProvider,
    veoVeoStreamingProvider,
  ]) {
    await run(factory, movie, [], "PROVIDER_UNAUTHORIZED", "");
  }
  // TypeScript HLS trusts the primary ID even when IMDb explicitly conflicts.
  // Keep its result visible and check Rust stops before requesting the catalog.
  const conflict = { ...details, imdbId: "tt7654321", contentType: { name: "Сериалы" } };
  await run(veoVeoEmbedProvider, series, [lookup, conflict]);
  assert.equal(cases.at(-1).expected, null);
  await run(veoVeoStreamingProvider, series, [lookup, conflict, [row]]);
  const direct = cases.at(-1);
  assert.equal(direct.expected.options[0].access.url, manifest.url);
  direct.rustExpected = null;
  direct.rustRequestCount = 2;
  return cases;
}
