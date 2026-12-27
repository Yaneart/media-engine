import assert from "node:assert/strict";
import {
  aderomStreamingProvider,
  aniLibertyStreamingProvider,
  kodikStreamingProvider,
} from "../packages/providers/dist/index.js";

// A null response represents a 404 for the two explicitly optional resources.
async function fixture(factory, query, responses, expectedCount, titles) {
  const requests = [];
  const key = factory === kodikStreamingProvider ? "synthetic-kodik" : "";
  const adapter = factory({
    apiKey: key,
    fetch: async (input) => {
      const body = responses[requests.length];
      requests.push(String(input));
      assert.notEqual(body, undefined);
      return body === null ? new Response(null, { status: 404 }) : Response.json(body);
    },
  });
  const fixture = { provider: adapter.name, key, query, responses, requests, titles };
  if (expectedCount === "invalid") {
    const expectedCode = "PROVIDER_INVALID_RESPONSE";
    await assert.rejects(adapter.getAvailability(query, {}), { code: expectedCode });
    assert.equal(requests.length, responses.length);
    return { ...fixture, expectedCode };
  }
  let expected = titles ? null : await adapter.getAvailability(query, {});
  for (const title of titles ?? []) {
    if (expected) break;
    expected = await adapter.getAvailability({ ...query, title }, {});
  }
  assert.equal(requests.length, responses.length);
  assert.equal(expected?.options.length ?? 0, expectedCount);
  return { ...fixture, expected };
}

export async function animeCases() {
  const series = { type: "series", ids: { kinopoisk: "47", imdb: "tt1234567" } };
  const anime = {
    type: "anime",
    animeKind: "tv",
    ids: { shikimori: "11", kinopoisk: "47" },
    title: "Стеклянный мир",
    year: 2025,
  };
  const episode = {
    ...anime,
    seasonNumber: 2,
    episodeNumber: 1,
    absoluteEpisodeNumber: 13,
    animeReleaseEpisode: {
      releaseIndex: 1,
      releaseEpisodeNumber: 1,
      releaseEpisodeCounts: [12, 2],
    },
  };
  const dub = {
    id: "film-1",
    type: "foreign-movie",
    title: anime.title,
    year: 2025,
    kinopoisk_id: 47,
    link: "//kodik.test/main",
    translation: { title: "Озвучка", id: 2, type: "voice" },
    quality: "BDRip 1080p",
  };
  const subs = {
    ...dub,
    id: "film-2",
    translation: { title: "Субтитры", type: "subtitles" },
    blocked_countries: ["RU"],
  };
  const split = {
    ...dub,
    type: "anime-serial",
    shikimori_id: "11",
    seasons: { 3: { episodes: { 1: "//kodik.test/one", 2: "//kodik.test/two" } } },
    blocked_seasons: { 3: true },
  };
  const movie = { ...series, type: "movie" };
  const release = {
    id: 88,
    year: 2025,
    name: { main: "Glass", alternative: "Город; Стеклянный-Мир" },
  };
  const hls = {
    id: "first",
    ordinal: 1,
    name: "Начало",
    hls_720: "https://cdn.test/mobile.m3u8",
    hls_1080: "https://cdn.test/main.m3u8",
    hls_480: "http://127.0.0.1/private",
  };
  const details = {
    ...release,
    episodes: [hls, hls, { id: "next", ordinal: 2, hls_480: "https://cdn.test/next.m3u8" }],
  };
  const record = {
    title: anime.title,
    kinopoisk_id: 47,
    year: "2025",
    category: "Сериал",
    translation: [{ name: "A" }],
  };
  const wiki = { query: { search: [{ title: "Q42" }] } };
  const claim = { mainsnak: { datavalue: { value: "47" } } };
  const claims = { claims: { P2603: [claim, claim] } };
  const byImdb = { type: "series", ids: { imdb: series.ids.imdb } };
  const kodik = kodikStreamingProvider,
    liberty = aniLibertyStreamingProvider,
    aderom = aderomStreamingProvider;
  return Promise.all([
    fixture(
      kodik,
      movie,
      [{ results: [] }, { results: [dub, subs, dub, { ...dub, imdb_id: "tt0000001" }] }],
      2,
    ),
    fixture(kodik, movie, [{ results: [{ ...dub, link: "https://localhost/private" }] }], 0),
    fixture(kodik, episode, [{ results: [split] }], 1),
    fixture(kodik, { ...episode, absoluteEpisodeNumber: 12 }, [{ results: [split] }], 0),
    fixture(
      kodik,
      { ...series, seasonNumber: 3, episodeNumber: 2 },
      [{ results: [{ ...split, type: "foreign-serial" }] }],
      1,
    ),
    fixture(kodik, anime, [{ results: [split] }], 1),
    fixture(liberty, anime, [[release], details], 3),
    fixture(liberty, episode, [[release], { ...details, is_blocked_by_geo: true }], 2),
    fixture(
      liberty,
      episode,
      [[release], { ...details, episodes: [hls, { ...hls, id: "other" }] }],
      0,
    ),
    fixture(liberty, episode, [[release, { ...release, id: 89 }]], 0),
    fixture(liberty, episode, [[release], null], 0),
    fixture(liberty, { ...episode, title: "Другой" }, [[], [release], details], 2, [
      "Другой",
      anime.title,
    ]),
    fixture(liberty, { ...episode, title: "Общее название" }, [[release], details], 2, [
      anime.title,
    ]),
    fixture(liberty, { ...episode, ids: { kinopoisk: "47" } }, [], 0),
    fixture(aderom, byImdb, [wiki, claims, record, "iframe"], 1),
    fixture(aderom, byImdb, [{ query: { search: [{ title: "Q42" }, { title: "Q2" }] } }], 0),
    fixture(aderom, anime, [record], 0),
    fixture(aderom, series, [record, null], 0),
    fixture(aderom, episode, [], 0),
    fixture(aderom, series, [{ ...record, kinopoisk_id: "67" }], "invalid"),
    fixture(kodik, movie, [{ results: [{ id: "invalid" }] }], "invalid"),
    fixture(liberty, episode, [[release], { ...details, episodes: [{ ordinal: 1 }] }], "invalid"),
  ]);
}
