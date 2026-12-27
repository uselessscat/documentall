import { describe, expect, it } from "vitest";
import { isA, kindLabel, uniqueKind } from "../../../src/lib/model/kinds";
import { library } from "../support/fixtures";

describe("kinds", () => {
  it("knows composed types", () => {
    const { profile } = library();
    expect(isA(profile, "library::fr", "_std::docs::fr")).toBe(true);
    expect(isA(profile, "library::fr", "_std::docs::adr")).toBe(false);
    expect(kindLabel(profile, "library::fr")).toBe("Functional requirement");

    const unlabeled = { label: null, fields: {}, children: [], local_types: [], owner: null };
    profile.types["process::base"] = { ...unlabeled, components: [] };
    profile.types["process::commented"] = { ...unlabeled, components: ["process::base"] };
    profile.types["app::activity"] = { ...unlabeled, components: ["process::commented"] };
    expect(kindLabel(profile, "process::base")).toBe("base");
    expect(kindLabel(profile, "process::commented")).toBe("commented");
    expect(kindLabel(profile, "app::activity")).toBe("activity");
  });

  it("names a type by the end that no other has", () => {
    const kinds = ["docs::user::cli", "docs::internal::cli", "docs::internal::module", "cli"];
    expect(kinds.map((kind) => uniqueKind(kinds, kind))).toEqual(["user::cli", "internal::cli", "module", "cli"]);
  });
});
