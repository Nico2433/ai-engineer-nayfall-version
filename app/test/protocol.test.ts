import { expect, test } from "bun:test";
import { PROTOCOL, protocolMismatch } from "../src/game";
import { FakeGame } from "./fakes";

test("a mod with the same protocol is accepted", async () => {
  const game = new FakeGame();
  expect(protocolMismatch(await game.hello())).toBeUndefined();
});

test("a mod with an older or newer protocol names the side to update", async () => {
  const game = new FakeGame();
  game.protocol = PROTOCOL - 1;
  expect(protocolMismatch(await game.hello())).toContain("Update the mod");
  game.protocol = PROTOCOL + 1;
  expect(protocolMismatch(await game.hello())).toContain("Update the app");
});

test("a mod without a protocol (from before protocol versions) is told to update", async () => {
  const game = new FakeGame();
  game.protocol = undefined;
  const mismatch = protocolMismatch(await game.hello());
  expect(mismatch).toContain("protocol missing");
  expect(mismatch).toContain("Update the mod");
});
