import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  LOCATION_MODES,
  isKnownLocationMode,
  isManualLocationMode,
  nextModeForLocationPill,
  nextModeForLockToggle,
  shouldMapTapMoveUser,
  shouldAcceptGpsFix,
} from "../location-mode.js";

const { LIVE_GPS, MANUAL_UNLOCKED, MANUAL_LOCKED } = LOCATION_MODES;

describe("location mode transitions", () => {
  it("location pill switches live GPS into manual placement", () => {
    assert.equal(nextModeForLocationPill(LIVE_GPS), MANUAL_UNLOCKED);
  });
  it("location pill toggles lock while in manual modes", () => {
    assert.equal(nextModeForLocationPill(MANUAL_UNLOCKED), MANUAL_LOCKED);
    assert.equal(nextModeForLocationPill(MANUAL_LOCKED), MANUAL_UNLOCKED);
  });
  it("lock toggle flips manual lock and ignores live GPS", () => {
    assert.equal(nextModeForLockToggle(MANUAL_UNLOCKED), MANUAL_LOCKED);
    assert.equal(nextModeForLockToggle(MANUAL_LOCKED), MANUAL_UNLOCKED);
    assert.equal(nextModeForLockToggle(LIVE_GPS), LIVE_GPS);
  });
});

describe("location mode guards", () => {
  it("only unlocked manual mode moves the user on map tap", () => {
    assert.equal(shouldMapTapMoveUser(MANUAL_UNLOCKED), true);
    assert.equal(shouldMapTapMoveUser(MANUAL_LOCKED), false);
    assert.equal(shouldMapTapMoveUser(LIVE_GPS), false);
  });
  it("only live GPS mode accepts geolocation fixes", () => {
    assert.equal(shouldAcceptGpsFix(LIVE_GPS), true);
    assert.equal(shouldAcceptGpsFix(MANUAL_UNLOCKED), false);
    assert.equal(shouldAcceptGpsFix(MANUAL_LOCKED), false);
  });
  it("classifies modes", () => {
    assert.equal(isManualLocationMode(MANUAL_LOCKED), true);
    assert.equal(isManualLocationMode(LIVE_GPS), false);
    assert.equal(isKnownLocationMode("bogus"), false);
    assert.equal(isKnownLocationMode(MANUAL_UNLOCKED), true);
  });
});
