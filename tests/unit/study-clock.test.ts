import assert from "node:assert/strict";
import test from "node:test";
import { createStudyClock } from "../../apps/desktop/src/features/study-clock.ts";

test("study time starts on interaction and stops after the inactivity window", () => {
  const clock = createStudyClock(1000);
  assert.equal(clock.read(5500), 0);
  clock.interact(6000);
  assert.equal(clock.read(16000), 10_000);
  assert.equal(clock.read(90_000), 60_000);
  clock.interact(92_000);
  assert.equal(clock.read(95_000), 63_000);
});

test("a blur and repeated save carry the same total until another interaction", () => {
  const clock = createStudyClock(0);
  clock.interact(100);
  clock.pause(2100);
  clock.pause(30_000);
  assert.equal(clock.read(35_000), 2000);
  clock.interact(50_000);
  assert.equal(clock.read(52_000), 4000);
});
