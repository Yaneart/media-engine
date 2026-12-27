import assert from "node:assert/strict";
import { mock } from "node:test";
import { setImmediate } from "node:timers/promises";
import { MediaEngine } from "../packages/core/dist/index.js";
import {
  collapsStreamingProvider,
  allohaStreamingProvider,
  videoHubStreamingProvider,
} from "../packages/providers/dist/index.js";

const now = 1700000000000;
mock.timers.enable({ apis: ["Date"], now });
const key = "fixture-token";
const input = { type: "movie", title: "Orbit", year: 2025, ids: { kinopoisk: "43" } };
const embed = "collaps-streaming",
  failed = "alloha-streaming",
  direct = "videohub-streaming";
const payloads = {
  [embed]: [
    {
      results: [
        {
          id: 42,
          kinopoisk_id: "43",
          type: "film",
          name: "Orbit",
          iframe_url: "//player.test/watch",
        },
      ],
    },
  ],
  [failed]: [{ status: "error", error_info: "token invalid" }],
  [direct]: [
    { isSerial: false, items: [{ vkId: 1 }] },
    { sources: { mpegHighUrl: "https://cdn.test/1.mp4" } },
  ],
};
async function run(order, progressive) {
  const fetchFor = (name) => {
    const queue = [...payloads[name]];
    return async () => {
      if (queue.length === payloads[name].length)
        for (let delay = order.indexOf(name); delay > 0; delay--) await setImmediate();
      return Response.json(queue.shift());
    };
  };
  const sdk = new MediaEngine({
    streamingProviders: [
      collapsStreamingProvider({ apiKey: key, fetch: fetchFor(embed) }),
      allohaStreamingProvider({
        apiKey: key,
        allowApiKeyInEmbedUrl: true,
        fetch: fetchFor(failed),
      }),
      videoHubStreamingProvider({ fetch: fetchFor(direct) }),
    ],
  });
  const options = { playbackUserAgent: "Test/1" };
  if (!progressive) return sdk.getAvailability(input, options);
  const frames = [];
  for await (const frame of sdk.getAvailabilityProgressively(input, options))
    frames.push(structuredClone(frame));
  assert.equal(frames[0].availability.options[0].provider, order[0]);
  assert.equal(frames.at(-1).state, "complete");
  return frames;
}
const cases = [];
for (const order of [
  [embed, failed, direct],
  [direct, failed, embed],
]) {
  const ordinary = await run(order, false);
  const frames = await run(order, true);
  assert.deepEqual(ordinary, frames.at(-1).availability);
  cases.push({ order, ordinary, frames });
}
assert.deepEqual(cases[0].ordinary, cases[1].ordinary);
console.log(JSON.stringify({ key, input, payloads, cases }));
