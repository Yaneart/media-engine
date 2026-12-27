import assert from "node:assert/strict";
import {
  filmixStreamingProvider,
  videoHubStreamingProvider,
} from "../packages/providers/dist/index.js";

const now = () => 1700000000000;
const userAgent = "Test/1";
const key = "synthetic";
const filmixBase = "https://filmix-api.test/api/v2";

async function replay(query, responses, filmix = false, invalid = false) {
  const requests = [];
  const fetch = async (input, init) => {
    if (!filmix) assert.equal(new Headers(init.headers).get("user-agent"), userAgent);
    requests.push(String(input));
    return Response.json(responses[requests.length - 1]);
  };
  const create = () =>
    filmix
      ? filmixStreamingProvider({
          fetch,
          now,
          baseUrl: filmixBase,
          token: key,
          deviceId: "0123456789abcdef",
        })
      : videoHubStreamingProvider({ fetch, now });
  const instance = create();
  const context = { playbackUserAgent: userAgent };
  const settings = filmix ? { key, filmixBase } : {};
  if (invalid) {
    const expectedCode = "PROVIDER_INVALID_RESPONSE";
    await assert.rejects(instance.getAvailability(query, context), { code: expectedCode });
    return { provider: instance.name, query, responses, requests, expectedCode, ...settings };
  }
  const expected = await instance.getAvailability(query, context);
  const partials = [];
  if (!filmix) {
    const ordinary = requests.splice(0);
    let complete = 0;
    for await (const snapshot of create().getAvailabilityProgressively(query, context)) {
      if (snapshot.state === "complete") {
        complete++;
        assert.deepEqual(snapshot.availability, expected);
      } else partials.push(snapshot.availability);
    }
    assert.equal(complete, 1);
    assert.deepEqual(requests, ordinary);
  }
  assert.equal(requests.length, responses.length);
  return {
    provider: instance.name,
    query,
    responses,
    requests,
    expected,
    userAgent,
    partials,
    ...settings,
  };
}

export async function directCases() {
  const movie = { type: "movie", title: "Солнце", year: 2025, ids: { kinopoisk: "201" } };
  const series = { ...movie, type: "series", seasonNumber: 1, episodeNumber: 2 };
  const anime = {
    ...series,
    type: "anime",
    ids: { ...series.ids, shikimori: "31" },
    seasonNumber: 2,
    episodeNumber: 1,
    absoluteEpisodeNumber: 3,
    animeReleaseEpisode: { releaseIndex: 1, releaseEpisodeNumber: 1, releaseEpisodeCounts: [2, 1] },
  };
  const film = {
    title: movie.title,
    id: 404,
    section: 1,
    year: movie.year,
    alt_name: "sun",
    original_title: "Sun",
  };
  const show = { ...film, section: 7 };
  const localized = { ...film, title: "Другое", original_title: null, id: 405 };
  const track = { translation: "Студия", link: "https://video.test/film_[480,720,1080].mp4?t=12" };
  const other = { link: "https://video.test/movie_%s.mp4", qualities: [720, 480] };
  const blocked = { translation: "Недоступно в регионе", ...other };
  const movieLinks = [
    blocked,
    track,
    track,
    { ...track, link: "https://video.test/abuse_[480].mp4" },
    { ...track, link: "http://127.0.0.1/film_[480].mp4" },
  ];
  const playlist = { 1: { Zulu: [null, other], Alpha: { 2: track } } };
  const video = {
    sources: {
      mpeg2kUrl: "https://cdn.test/a.mp4",
      mpeg4kUrl: "https://cdn.test/b.mp4",
      mpegHighUrl: "https://cdn.test/b.mp4",
      mpegLowUrl: "http://cdn.test/c.mp4",
      mpegTinyUrl: "https://localhost/c.mp4",
    },
  };
  const episode = {
    season: 1,
    episode: 2,
    vkId: 2,
    voiceType: "Многоголосый",
    voiceStudio: "Студия",
  };
  const batch = {
    isSerial: true,
    titleName: "Солнце",
    items: [
      { ...episode, episode: 1, vkId: "1" },
      episode,
      { ...episode, vkId: "3", voiceType: "Дубляж", voiceStudio: null },
      { ...episode, vkId: "4" },
      { ...episode, vkId: "5" },
    ],
  };
  const cases = [
    await replay(
      movie,
      [[localized, film], { ...film, player_links: { movie: movieLinks } }],
      true,
    ),
    await replay(series, [[show], { ...show, player_links: { playlist } }], true),
    await replay(movie, [[film, { ...film, id: 410 }]], true),
    await replay(movie, [[film], { ...localized, player_links: { movie: [track] } }], true),
    await replay(movie, [[localized], { ...localized, player_links: { movie: [track] } }], true),
    await replay({ ...series, year: undefined }, [], true),
    await replay(series, [batch, video, video, video, {}]),
    await replay(movie, [{ isSerial: false, items: [{ vkId: "55" }] }, video]),
    await replay(anime, [{ isSerial: true, items: [{ ...episode, episode: 1 }] }, video]),
    await replay(anime, [{ isSerial: true, items: [episode] }]),
    await replay({ ...anime, ids: { kinopoisk: "201" } }, []),
    await replay(movie, [{ isSerial: false, items: [{ vkId: "55" }] }, { sources: {} }]),
    await replay(
      movie,
      [[film], { ...film, player_links: { movie: [{ link: "invalid" }] } }],
      true,
      true,
    ),
    await replay(movie, [{ isSerial: false, items: [{ vkId: "55" }] }, {}], false, true),
    await replay(movie, [{ isSerial: false, items: [{ vkId: "/error" }] }], false, true),
  ];
  assert.deepEqual(
    cases[0].expected.options.map((v) => v.quality.height),
    [720, 480],
  );
  assert.equal(cases[1].expected.options.length, 4);
  assert.equal(cases[6].partials.length, 3);
  assert.equal(cases[6].expected.options.length, 4);
  assert.equal(cases[8].expected.options[0].episode.absoluteEpisodeNumber, 3);
  return cases;
}
