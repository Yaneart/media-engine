import assert from "node:assert/strict";
import { test } from "node:test";

import { ProviderError } from "@media-engine/core";
import { rutubeStreamingProvider } from "./index.js";

test("rutubeStreamingProvider maps one exact public full movie to the official embed", async () => {
  const requests: Request[] = [];
  const videoId = "a".repeat(32);
  const embedUrl = `https://rutube.test/play/embed/${videoId}`;
  const provider = rutubeStreamingProvider({
    baseUrl: "https://rutube.test",
    now: () => Date.parse("2026-08-22T12:00:00.000Z"),
    fetch: async (input, init) => {
      const request = new Request(input, init);
      requests.push(request);
      return requests.length === 1
        ? Response.json({ results: [createCandidate()] })
        : Response.json({ title: "Начало (фильм, 2010)" });
    },
  });

  const result = await provider.getAvailability({ type: "movie", title: "Начало", year: 2010 }, {});

  assert.equal(requests.length, 2);
  assert.equal(new URL(requests[0]!.url).searchParams.get("query"), "Начало 2010");
  assert.equal(requests[1]?.url, `https://rutube.test/api/play/options/${videoId}/?format=json`);
  assert.equal(requests[1]?.headers.get("Referer"), embedUrl);
  assert.equal(result?.options[0]?.player.kind, "embed");
  assert.equal(result?.options[0]?.player.label, "Rutube");
  assert.equal(result?.options[0]?.access.url, embedUrl);
  assert.equal(result?.options[0]?.sourceUrl, `https://rutube.test/video/${videoId}/`);
  assert.equal(result?.checkedAt, "2026-08-22T12:00:00.000Z");
});

test("rutubeStreamingProvider retries exact matches after confirmed embed blocks", async () => {
  const first = "a".repeat(32);
  const second = "b".repeat(32);
  const third = "c".repeat(32);
  const checks: string[] = [];
  const provider = rutubeStreamingProvider({
    fetch: async (input) => {
      const path = new URL(input).pathname;
      if (path === "/api/search/video/") {
        return Response.json({
          results: [first, second, third].map((id) => createCandidate({ id })),
        });
      }
      checks.push(path);
      if (path.includes(third)) return Response.json({ title: "Начало (фильм, 2010)" });
      return Response.json(
        { detail: { type: "blocking_rule" } },
        { status: path.includes(first) ? 404 : 244 },
      );
    },
  });

  const result = await provider.getAvailability({ type: "movie", title: "Начало", year: 2010 }, {});

  assert.deepEqual(
    checks,
    [first, second, third].map((id) => `/api/play/options/${id}/`),
  );
  assert.equal(result?.options[0]?.access.url, `https://rutube.ru/play/embed/${third}`);
});

test("rutubeStreamingProvider omits blocked embeds and preserves inconclusive matches", async () => {
  for (const { detail, status, expected } of [
    { detail: { type: "blocking_rule" }, status: 404, expected: false },
    { detail: "Not found", status: 404, expected: true },
    { detail: "Service unavailable", status: 503, expected: true },
  ]) {
    const provider = rutubeStreamingProvider({
      fetch: async (input) =>
        new URL(input).pathname === "/api/search/video/"
          ? Response.json({ results: [createCandidate()] })
          : Response.json({ detail }, { status }),
    });
    const result = await provider.getAvailability(
      { type: "movie", title: "Начало", year: 2010 },
      {},
    );
    assert.equal(Boolean(result), expected);
  }
});

test("rutubeStreamingProvider rejects noisy, restricted, short, and unsupported results", async () => {
  let calls = 0;
  const provider = rutubeStreamingProvider({
    baseUrl: "https://rutube.test",
    fetch: async () => {
      calls += 1;
      return Response.json({
        results: [
          createCandidate({ title: "Начало 2010 обзор фильма" }),
          createCandidate({ is_paid: true }),
          createCandidate({ duration: 120 }),
        ],
      });
    },
  });

  assert.equal(
    await provider.getAvailability({ type: "movie", title: "Начало", year: 2010 }, {}),
    null,
  );

  for (const query of [
    { type: "movie" as const, title: "Начало" },
    { type: "series" as const, title: "Silo", year: 2023 },
    { type: "movie" as const, title: "Начало", year: 2010, seasonNumber: 1 },
    {
      type: "movie" as const,
      title: "Начало",
      year: 2010,
      providers: ["other-provider"],
    },
  ]) {
    assert.equal(await provider.getAvailability(query, {}), null);
  }
  assert.equal(calls, 1);
});

test("rutubeStreamingProvider preserves cancellation and typed schema failures", async () => {
  const controller = new AbortController();
  const cancellation = new Error("caller cancelled");
  const cancellingProvider = rutubeStreamingProvider({
    fetch: async (_input, init) =>
      new Promise<Response>((_resolve, reject) => {
        init?.signal?.addEventListener("abort", () => reject(init.signal?.reason), { once: true });
      }),
  });
  const pending = cancellingProvider.getAvailability(
    { type: "movie", title: "Начало", year: 2010 },
    { signal: controller.signal },
  );
  await new Promise((resolve) => setImmediate(resolve));
  controller.abort(cancellation);
  await assert.rejects(pending, (error) => error === cancellation);

  const invalidProvider = rutubeStreamingProvider({
    fetch: async () => Response.json({ data: [] }),
  });
  await assert.rejects(
    invalidProvider.getAvailability({ type: "movie", title: "Начало", year: 2010 }, {}),
    (error) => {
      assert.ok(error instanceof ProviderError);
      assert.equal(error.code, "PROVIDER_INVALID_RESPONSE");
      return true;
    },
  );
});

test("rutubeStreamingProvider preserves caller cancellation during embed validation", async () => {
  const controller = new AbortController();
  const cancellation = new Error("caller cancelled validation");
  const provider = rutubeStreamingProvider({
    fetch: async (input) => {
      if (new URL(input).pathname === "/api/search/video/") {
        return Response.json({ results: [createCandidate()] });
      }
      controller.abort(cancellation);
      throw cancellation;
    },
  });

  await assert.rejects(
    provider.getAvailability(
      { type: "movie", title: "Начало", year: 2010 },
      { signal: controller.signal },
    ),
    (error) => error === cancellation,
  );
});

function createCandidate(overrides: Record<string, unknown> = {}) {
  return {
    id: "a".repeat(32),
    title: "Начало (фильм, 2010)",
    duration: 8_888,
    category: { id: 4 },
    is_hidden: false,
    is_deleted: false,
    is_adult: false,
    is_locked: false,
    is_audio: false,
    is_paid: false,
    is_livestream: false,
    ...overrides,
  };
}
