import { describe, expect, it } from "vitest";
import { isA, kindLabel } from "../../../src/lib/model/kinds";
import { library } from "../support/fixtures";

describe("kinds", () => {
  it("knows composed types", () => {
    const { profile } = library();
    expect(isA(profile, "library::fr", "_std::docs::fr")).toBe(true);
    expect(isA(profile, "library::fr", "_std::docs::adr")).toBe(false);
    expect(kindLabel(profile, "library::fr")).toBe("Functional requirement");
  });
});
