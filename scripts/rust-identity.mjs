// Offline reference for the identity fields only. No ranking or metadata snapshots.
import { DefaultMergeStrategy, IdentityResolver } from "../packages/core/dist/index.js";
import {
  wikidataIdentitySource,
  aniListIdentitySource,
  shikimoriIdentitySource,
  shikimoriCinemaIdentitySource,
  aderomIdentitySource,
} from "../packages/providers/dist/index.js";

const factories = [
  wikidataIdentitySource,
  aniListIdentitySource,
  shikimoriIdentitySource,
  shikimoriCinemaIdentitySource,
  aderomIdentitySource,
];
const resolutions = [];
async function resolve(type, ids, enabled, replies) {
  const calls = [];
  const sources = enabled.map((i) =>
    factories[i]({
      async fetch(input, init) {
        const url = new URL(input);
        const key = url.searchParams.get("action") ?? url.host + url.pathname;
        if (!Object.hasOwn(replies, key)) throw Error(key);
        const response = replies[key];
        calls.push({ url: url.href, body: init?.body ? JSON.parse(init.body) : null, response });
        return response === null ? new Response("", { status: 503 }) : Response.json(response);
      },
    }),
  );
  const result = await new IdentityResolver(sources).resolve(type, ids);
  if (
    result.diagnostics.some((d) => d.code === "SOURCE_ERROR") &&
    !calls.some((c) => c.response === null)
  )
    throw Error("missing reply");
  resolutions.push({ type, ids, enabled, calls, result });
}
const statement = (value) => ({ mainsnak: { datavalue: { value } } });
const wiki = {
  query: { query: { searchinfo: { totalhits: 1 }, search: [{ title: "Q11" }] } },
  wbgetentities: {
    entities: {
      Q11: {
        id: "Q11",
        claims: {
          P31: [statement({ id: "Q11424" })],
          P345: [statement("tt1234567")],
          P4947: [statement(42)],
          P2603: [statement(44), { ...statement(45), rank: "deprecated" }],
        },
      },
    },
  },
};
await resolve("movie", { imdb: " TT1234567 " }, [0], wiki);
await resolve("series", { tmdb: "042" }, [0], wiki);
await resolve("movie", { wikidata: "q11" }, [0], wiki);
await resolve("movie", { tmdb: 42 }, [0], {
  query: { query: { searchinfo: { totalhits: 2 }, search: [{ title: "Q11" }, { title: "Q12" }] } },
});
const claims = wiki.wbgetentities.entities.Q11.claims;
await resolve("series", { tmdb: "42" }, [0], {
  ...wiki,
  wbgetentities: {
    entities: {
      Q11: {
        id: "Q11",
        claims: {
          ...claims,
          P31: [statement({ id: "Q5398426" })],
          P4983: [statement(42)],
          P2603: [statement(44), statement(45)],
        },
      },
    },
  },
});
await resolve("anime", { aniList: "202" }, [0], {
  ...wiki,
  wbgetentities: {
    entities: {
      Q11: {
        id: "Q11",
        claims: {
          ...claims,
          P8729: [statement(202)],
          P4086: [statement(101)],
        },
      },
    },
  },
});
const links = [
  {
    entry_type: "Anime",
    entry_id: 101,
    kind: "myanimelist",
    url: "https://myanimelist.net/anime/101",
  },
  {
    entry_type: "Anime",
    entry_id: 101,
    kind: "kinopoisk",
    url: "https://www.kinopoisk.ru/series/99/",
  },
];
const anime = {
  "graphql.anilist.co/": { data: { Media: { id: 202, idMal: 101 } } },
  "shikimori.one/api/animes/101": { id: 101, myanimelist_id: 101 },
  "shikimori.one/api/animes/101/external_links": links,
  "aderom.net/api/99": {
    kinopoisk_id: 99,
    category: "Аниме",
    myanimelist_id: 101,
    worldart_id: 77,
  },
  query: null,
};
await resolve("anime", { aniList: "202" }, [0, 1, 2, 3, 4], anime);
await resolve("anime", { myAnimeList: "101" }, [1, 2, 3], anime);
await resolve("anime", { shikimori: "101", kinopoisk: "98" }, [3], anime);
await resolve("anime", { shikimori: 101 }, [2, 3], {
  ...anime,
  "shikimori.one/api/animes/101": { id: 102, myanimelist_id: 999 },
  "shikimori.one/api/animes/101/external_links": links.map((l) => ({ ...l, entry_id: 102 })),
});
await resolve("anime", { shikimori: 101 }, [2, 3], {
  ...anime,
  "shikimori.one/api/animes/101": { id: 101, myanimelist_id: 999 },
});
await resolve("series", { kinopoisk: 99 }, [4], anime);
await resolve("anime", { shikimori: 101 }, [3], {
  ...anime,
  "shikimori.one/api/animes/101/external_links": [
    ...links,
    { ...links[1], url: "http://kinopoisk.ru/film/100" },
  ],
});
await resolve("anime", { shikimori: 101 }, [3], {
  ...anime,
  "shikimori.one/api/animes/101/external_links": [
    ...links,
    links[1],
    { ...links[1], url: "http://kinopoisk.ru.invalid/film/100" },
  ],
});

await resolve("anime", { shikimori: 101 }, [1, 2, 3, 4], {
  ...anime,
  "shikimori.one/api/animes/101/external_links": [links[1]],
  "aderom.net/api/99": { kinopoisk_id: 99, category: "Аниме", myanimelist_id: 102 },
});
resolutions.at(-1).scenario = "revoked-anchor";

const merges = [];
const strategy = new DefaultMergeStrategy();
function compare(details, query, entries) {
  const warnings = [];
  const context = {
    query,
    language: query.language,
    warnings,
    includeIrrelevantSearchResults: true,
  };
  const input = entries.map(({ provider, ...item }) => ({ provider, item, details: item }));
  const rows = details
    ? [strategy.mergeDetails(input, context)]
        .filter(Boolean)
        .map((item) => ({ item, sources: item.sourceProviders }))
    : strategy.mergeSearchResults(input, context);
  const result = rows.map(({ item, sources }) => ({
    id: item.id,
    type: item.type,
    title: item.title,
    originalTitle: item.originalTitle ?? null,
    alternativeTitles: item.alternativeTitles ?? [],
    year: item.year ?? null,
    ids: item.ids ?? {},
    providers: sources.map((s) => s.provider),
  }));
  merges.push({
    details,
    query,
    entries,
    result,
    warnings: warnings.map(({ code, provider }) => ({ code, provider })),
  });
}
const a = {
  provider: "tmdb",
  id: "a",
  type: "series",
  title: "Orbit",
  originalTitle: "Órbit!",
  year: 2024,
  ids: { tmdb: "42" },
};
const b = {
  provider: "shikimori",
  id: "b",
  type: "anime",
  title: "Орбита",
  alternativeTitles: ["Orbit"],
  year: 2024,
  ids: { shikimori: "101" },
};
const c = {
  provider: "cinemeta",
  id: "c",
  type: "series",
  title: "Полёт",
  year: 2025,
  ids: { tmdb: "42", imdb: "tt1234567" },
};
compare(false, { language: "ru" }, [b, a]);
const official = { ...c, provider: "tmdb-official" };
const wikidata = { ...c, provider: "wikidata", id: "wiki", title: "Орбита", year: 2024 };
compare(false, {}, [official, wikidata]);
compare(true, { type: "series", ids: c.ids }, [official, wikidata]);
compare(false, {}, [c, { ...a, ids: { tmdb: "42", imdb: "tt7654321" } }]);
compare(true, { type: "series", ids: a.ids }, [
  c,
  { ...a, ids: { tmdb: "42", imdb: "tt7654321" } },
]);
compare(false, {}, [
  c,
  a,
  { ...a, id: "d", type: "movie" },
  { ...a, id: "e", ids: { tmdb: "43" } },
  { ...a, id: "f", ids: {}, year: 2023 },
]);
compare(false, { title: "Орбита", language: "ru" }, [
  { ...a, alternativeTitles: ["Полет", "Орбита"] },
  b,
]);
compare(true, { type: "series", ids: a.ids, language: "ru" }, [
  b,
  c,
  a,
  { ...c, year: 2000 },
  { ...c, ids: { tmdb: "43" } },
  { ...c, provider: "tvmaze", title: "Полёт", ids: { imdb: "tt1234567" } },
]);
compare(true, { type: "anime", ids: b.ids, language: "ru" }, [{ ...a, year: 2010 }, b]);
compare(false, {}, [a, { ...a, id: "b", ids: {} }, { ...a, id: "c", ids: { tmdb: "43" } }]);
merges.at(-1).scenario = "title-bridge";
compare(true, { type: "series", ids: a.ids, language: "ru" }, [{ ...a, title: "Орбита" }, c, c]);
merges.at(-1).scenario = "duplicate-vote";
console.log(JSON.stringify({ resolutions, merges }, null, 2));
