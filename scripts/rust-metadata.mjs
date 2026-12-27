// Run the actual SDK offline. Rust replays these same bodies, including failures.
import assert from "node:assert/strict";
import { MediaEngine, mapAnimeReleasesToCanonicalSeasons } from "../packages/core/dist/index.js";
import * as p from "../packages/providers/dist/index.js";

const factories = {
  "tmdb-official": p.tmdbOfficialProvider,
  "shikimori-graphql": p.shikimoriGraphqlProvider,
  tmdb: p.tmdbProvider,
  cinemeta: p.cinemetaProvider,
  shikimori: p.shikimoriProvider,
  anilist: p.aniListProvider,
  tvmaze: p.tvMazeProvider,
  wikidata: p.wikidataProvider,
};
const poster = "https://img.test/p.jpg",
  backdrop = "https://img.test/b.jpg",
  imdb = "tt1234567";
const title = "Orbit",
  year = 2025,
  description = "Описание",
  date = "2025-01-01";
const movie = { type: "movie", language: "ru" },
  series = { ...movie, type: "series" },
  anime = { ...movie, type: "anime" };
const tmdb = {
  id: 10,
  title,
  overview: description,
  release_date: date,
  poster_path: "/p.jpg",
  backdrop_path: "/b.jpg",
  vote_average: 8,
  vote_count: 15000,
  external_ids: { imdb_id: imdb },
  genres: [{ id: 18, name: "Драма" }],
};
const meta = {
  name: title,
  description,
  poster,
  background: backdrop,
  imdbRating: "8",
  genres: ["Драма"],
  type: "movie",
  releaseInfo: String(year),
};
const addon = { ...meta, id: "tmdb:10", imdb_id: imdb };
const cinema = {
  ...meta,
  id: imdb,
  moviedb_id: 10,
  cast: ["Actor"],
  runtime: "93 min",
  country: "RU",
};
const shiki = {
  id: 101,
  name: title,
  russian: "Орбита",
  kind: "tv",
  episodes: 12,
  episodes_aired: 13,
  status: "ongoing",
  aired_on: date,
  description,
  score: "8.2",
  myanimelist_id: 101,
  image: { original: poster },
  genres: [{ name: "Drama", russian: "Драма" }],
};
const gql = {
  id: "101",
  malId: "101",
  name: title,
  russian: "Орбита",
  kind: "ona",
  episodes: 12,
  episodesAired: 13,
  description,
  status: "ongoing",
  score: 8.2,
  airedOn: { date, year },
  poster: { originalUrl: poster },
  screenshots: [{ originalUrl: backdrop }],
  genres: shiki.genres,
};
const ani = {
  type: "ANIME",
  id: 201,
  idMal: 101,
  title: { romaji: title },
  startDate: { year, month: 1, day: 1 },
  format: "SPECIAL",
  episodes: 1,
  status: "FINISHED",
  averageScore: 86,
  popularity: 3000,
  coverImage: { large: poster },
  bannerImage: backdrop,
  description,
};
const maze = {
  id: 33,
  name: title,
  premiered: date,
  summary: "<p>Orbit</p>",
  externals: { imdb },
  image: { original: poster },
  rating: { average: 8 },
  url: "https://www.tvmaze.com/shows/33",
};
const wiki = {
  results: {
    bindings: [
      Object.fromEntries(
        Object.entries({
          item: "http://www.wikidata.org/entity/Q10",
          instances: "http://www.wikidata.org/entity/Q11424",
          imdb,
          requestedLabel: title,
          requestedDescription: description,
          releaseDate: date + "T00:00:00Z",
        }).map(([k, value]) => [k, { type: k === "item" ? "uri" : "literal", value }]),
      ),
    ],
  },
};
const bodies = {
  "api.themoviedb.org/3/search/movie": { results: [{ id: 10 }] },
  ["api.themoviedb.org/3/find/" + imdb]: { movie_results: [{ id: 10 }] },
  "api.themoviedb.org/3/movie/10": tmdb,
  "api.themoviedb.org/3/tv/10": {
    ...tmdb,
    name: title,
    first_air_date: date,
    number_of_seasons: 1,
    number_of_episodes: 12,
    seasons: [
      { season_number: 0, episode_count: 1 },
      { season_number: 1, episode_count: 12 },
    ],
  },
  "api.themoviedb.org/3/discover/movie": {
    results: [{ ...tmdb, external_ids: null, genre_ids: [18] }],
  },
  "tmdb.stremio.ru/ru-RU/catalog/movie/tmdb.search/search=Orbit.json": { metas: [addon] },
  ["tmdb.stremio.ru/ru-RU/meta/movie/" + imdb + ".json"]: { meta: addon },
  "v3-cinemeta.strem.io/catalog/movie/top/search=Orbit.json": { metas: [cinema] },
  ["v3-cinemeta.strem.io/meta/movie/" + imdb + ".json"]: { meta: cinema },
  "shikimori.one/api/animes": [shiki],
  "shikimori.one/api/animes/101": shiki,
  "shikimori.one/api/animes/101/screenshots": [{ original: backdrop }],
  "shikimori.one/api/animes/101/roles": [
    { character: { name: "Star", russian: "Звезда", image: { original: "/star.jpg" } } },
    { person: { name: "Director" }, roles: ["Director", "Music"] },
  ],
  "shikimori.one/api/graphql": { data: { animes: [gql] } },
  "shikimori.io/api/graphql": { data: { animes: [gql] } },
  "shikimori.one/api/animes/101/related": [
    { relation: "Prequel", anime: { ...shiki, id: 100 } },
    { relation: "Side Story", anime: { ...shiki, id: 102, kind: "special" } },
  ],
  "graphql.anilist.co/": {
    data: {
      Page: { media: [ani], pageInfo: { hasNextPage: false } },
      Media: {
        ...ani,
        relations: {
          edges: [
            { node: ani, relationType: "SEQUEL" },
            { node: { type: "MANGA" }, relationType: "SOURCE" },
          ],
        },
      },
    },
  },
  "api.tvmaze.com/search/shows": [{ score: 0.8, show: maze }],
  "api.tvmaze.com/lookup/shows": maze,
  "api.tvmaze.com/shows/33/episodes": [
    { season: 1, number: 1 },
    { season: 1, number: 1 },
    { season: 2, number: 1 },
  ],
  "www.wikidata.org/w/api.php": { search: [{ id: "Q10", label: title, description: "film" }] },
  "query.wikidata.org/sparql": wiki,
};
const cases = [];
async function run(name, providers, op, query, changes = {}, configured = true) {
  const calls = [],
    missing = [];
  const fetch = async (input, init) => {
    const url = new URL(input),
      key = url.host + url.pathname;
    const value = Object.hasOwn(changes, key) ? changes[key] : bodies[key];
    if (value === undefined) missing.push(key);
    calls.push({
      key,
      params: Object.fromEntries(url.searchParams),
      variables: init?.body && JSON.parse(init.body).variables,
    });
    return Response.json(value ?? {}, { status: value === false ? 503 : 200 });
  };
  const counts = {};
  const sdk = new MediaEngine({
    providers: providers.map((k) => {
      const provider = factories[k]({
        fetch,
        ...(configured ? { apiKey: "fixture", userAgent: "fixture" } : {}),
      });
      const wrapped = { ...provider };
      for (const method of ["search", "getDetails", "getRelatedMedia"])
        if (provider[method]) {
          wrapped[method] = async (...args) => {
            const result = await provider[method](...args);
            counts[k] =
              method === "search"
                ? result.length
                : method === "getDetails"
                  ? Number(Boolean(result))
                  : (result?.relations.length ?? 0);
            return result;
          };
        }
      return wrapped;
    }),
  });
  const res = await sdk[op](query);
  assert.deepEqual(missing, [], name);
  const result =
    op === "search"
      ? res.results.map((r) => r.item)
      : op === "getDetails"
        ? res.details
        : res.relations;
  cases.push({
    name,
    providers,
    op,
    query,
    changes,
    configured,
    calls,
    result,
    counts,
    meta: res.meta.providers,
  });
}
for (const [provider, kind, ids] of [
  ["tmdb-official", movie, { imdb }],
  ["tmdb", movie, { imdb }],
  ["cinemeta", movie, { imdb }],
  ["wikidata", movie, { imdb }],
  ["tvmaze", series, { imdb }],
  ["shikimori-graphql", anime, { shikimori: "101" }],
  ["shikimori", anime, { shikimori: "101" }],
  ["anilist", anime, { aniList: "201" }],
]) {
  await run(provider + " search", [provider], "search", { ...kind, title, limit: 3 });
  await run(provider + " details", [provider], "getDetails", { ...kind, ids });
}
for (const [type, genre, id] of [
  ["movie", "Sci-Fi", 878],
  ["series", "Sci-Fi", 10765],
  ["series", "Talk-Show", 10767],
  ["series", "Reality-TV", 10764],
]) {
  const route = "api.themoviedb.org/3/discover/" + (type === "movie" ? "movie" : "tv");
  await run(
    type + " " + genre,
    ["tmdb-official"],
    "search",
    { type, language: "ru", genre, limit: 1 },
    {
      [route]: {
        results: [
          {
            ...tmdb,
            external_ids: null,
            genres: undefined,
            genre_ids: [id],
            name: title,
            first_air_date: date,
          },
        ],
      },
    },
  );
  assert.equal(cases.at(-1).calls[0].params.with_genres, String(id));
}
await run(
  "missing requested IMDb",
  ["tmdb-official", "tmdb"],
  "getDetails",
  { ...movie, ids: { imdb, tmdb: "10" } },
  { "api.themoviedb.org/3/movie/10": { ...tmdb, external_ids: null } },
);
await run(
  "conflicting addon identity",
  ["tmdb-official", "tmdb", "cinemeta"],
  "getDetails",
  { ...movie, ids: { imdb, tmdb: "10" } },
  { ["tmdb.stremio.ru/ru-RU/meta/movie/" + imdb + ".json"]: { meta: { ...addon, id: "tmdb:99" } } },
  false,
);
await run("seasons", ["tmdb-official"], "getDetails", { type: "series", ids: { tmdb: "10" } });
await run("discover", ["tmdb-official"], "search", {
  ...movie,
  genre: "Drama",
  year,
  minimumRating: 7.5,
  limit: 2,
});
await run(
  "fallback",
  ["tmdb-official", "tmdb", "cinemeta"],
  "search",
  { ...movie, title },
  {},
  false,
);
await run(
  "fallback details",
  ["tmdb-official", "tmdb", "cinemeta"],
  "getDetails",
  { ...movie, ids: { imdb } },
  { "api.themoviedb.org/3/movie/10": { ...tmdb, poster_path: null } },
);
const related = {
  ...anime,
  ids: { shikimori: "101", aniList: "201", myAnimeList: "101" },
  limit: 100,
};
await run("relations", ["shikimori", "anilist"], "getRelatedMedia", related);
await run("partial", ["shikimori", "anilist"], "getRelatedMedia", related, {
  "graphql.anilist.co/": false,
});
await run(
  "anime fallback",
  ["shikimori-graphql", "shikimori", "anilist"],
  "search",
  { ...anime, title },
  {},
  false,
);
await run(
  "composite",
  ["shikimori-graphql", "shikimori", "anilist"],
  "getDetails",
  { ...anime, ids: { myAnimeList: "101" } },
  { "shikimori.one/api/animes/101/screenshots": [] },
  false,
);
const ranked = [
  ["Orbit II", 8],
  ["Orbit", 8],
  ["Orbit III", 9],
  ["Orbit IV", 4],
  ["Other", 9],
].map(([name, score], i) => ({
  ...gql,
  name,
  russian: name,
  id: String(100 + i),
  malId: String(100 + i),
  score,
}));
for (const offset of [0, 1, 2])
  await run(
    "page " + offset,
    ["shikimori-graphql"],
    "search",
    { ...anime, title, minimumRating: 7, year, genre: "Drama", offset, limit: 1 },
    { "shikimori.io/api/graphql": { data: { animes: ranked } } },
  );
await run("ambiguous", ["tmdb-official"], "getDetails", { ids: { tmdb: "10" } });
await run(
  "missing Russian anchor",
  ["shikimori-graphql", "shikimori", "anilist"],
  "getDetails",
  { ...anime, ids: { myAnimeList: "101" } },
  { "shikimori.one/api/animes/101": { ...shiki, description: null } },
  false,
);
await run(
  "empty fallback",
  ["shikimori-graphql", "shikimori"],
  "search",
  { ...anime, title },
  { "shikimori.one/api/animes": [] },
  false,
);
await run(
  "tv gap",
  ["tvmaze"],
  "getDetails",
  { ...series, ids: { imdb } },
  {
    "api.tvmaze.com/shows/33/episodes": [
      { season: 1, number: 1 },
      { season: 1, number: 3 },
    ],
  },
);
await run("filter excludes", ["tmdb-official"], "search", { ...movie, title, minimumRating: 9 });
await run("no requests", ["tmdb-official"], "search", { ...movie, title, limit: 0 });
await run("ambiguous branch", ["shikimori"], "getRelatedMedia", related, {
  "shikimori.one/api/animes/101/related": [102, 102, 103].map((id) => ({
    relation: "Sequel",
    anime: { ...shiki, id },
  })),
});
await run("no language playback", ["shikimori-graphql"], "getDetails", {
  type: "anime",
  ids: { shikimori: "101" },
});
await run(
  "incomplete date",
  ["anilist"],
  "getDetails",
  { ...anime, ids: { aniList: "201" } },
  { "graphql.anilist.co/": { data: { Media: { ...ani, startDate: { year } } } } },
);
await run(
  "mixed",
  ["tmdb-official", "shikimori-graphql"],
  "search",
  { title, language: "ru", limit: 5 },
  { "api.themoviedb.org/3/search/tv": { results: [] } },
);
await run(
  "mixed partial",
  ["tmdb-official", "shikimori-graphql"],
  "search",
  { title, language: "ru", limit: 5 },
  {
    "api.themoviedb.org/3/search/tv": { results: [] },
    "shikimori.io/api/graphql": { errors: [{ message: "Invalid request" }] },
  },
);
// A page-relative API computes its offset from the requested page size.
const pageCalls = [];
const paged = new MediaEngine({
  providers: [
    p.shikimoriGraphqlProvider({
      userAgent: "fixture",
      fetch: async (_, init) => {
        const {
          variables: { page, limit },
        } = JSON.parse(init.body);
        pageCalls.push([page, limit]);
        return Response.json({
          data: {
            animes: Array.from({ length: limit }, (_, i) => {
              const id = String((page - 1) * limit + i + 1);
              return {
                id,
                malId: id,
                name: "Orbit " + id,
                airedOn: { year },
                poster: { originalUrl: poster },
              };
            }),
          },
        });
      },
    }),
  ],
});
const pageResult = await paged.search({ ...anime, year, limit: 2, offset: 50 });
assert.deepEqual(pageCalls, [
  [1, 50],
  [2, 2],
]);
assert.deepEqual(pageResult.results, []);

const seasons = [
  [
    [6, 6, 12],
    [12, 12],
  ],
  [[12], [12, 24]],
  [[13], [12, 1]],
  [[6], [12]],
  [[12, 0], [12]],
  [[1], [1, 0]],
  [[], [1]],
  [[1], []],
  [
    [3, 4, 5, 1, 2],
    [12, 3],
  ],
].map(([a, b]) => [a, b, mapAnimeReleasesToCanonicalSeasons(a, b) ?? null]);
console.log(JSON.stringify({ cases, bodies, seasons }));
