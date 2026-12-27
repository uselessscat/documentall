import { describe, expect, it } from "vitest";
import { isA, kindLabel, uniqueKind } from "../../../src/lib/model/kinds";
import { library } from "../support/fixtures";

describe("kinds", () => {
  it("knows composed types", () => {
    const { profile } = library();
    expect(isA(profile, "library::fr", "_std::docs::fr")).toBe(true);
    expect(isA(profile, "library::fr", "_std::docs::adr")).toBe(false);
  });

  it("uses explicit labels before falling back to the original type name", () => {
    const { profile } = library();
    const unlabeled = { label: null, fields: {}, children: [], local_types: [], owner: null };
    profile.types["process::base"] = { ...unlabeled, components: [] };
    profile.types["process::commented"] = { ...unlabeled, components: ["process::base"] };
    profile.types["app::activity"] = { ...unlabeled, components: ["process::commented"] };
    profile.types["app::boundary"] = { ...unlabeled, components: ["process::commented", "_std::docs::fr"] };
    profile.types["app::requirement"] = { ...unlabeled, components: ["library::fr"] };
    profile.types["app::special"] = { ...unlabeled, label: "Special activity", components: ["app::requirement"] };

    expect(kindLabel(profile, "process::base")).toBe("base");
    expect(kindLabel(profile, "process::commented")).toBe("commented");
    expect(kindLabel(profile, "app::activity")).toBe("activity");
    expect(kindLabel(profile, "app::boundary")).toBe("boundary");
    expect(kindLabel(profile, "app::requirement")).toBe("Functional requirement");
    expect(kindLabel(profile, "app::special")).toBe("Special activity");
  });

  it("names a type by the end that no other has", () => {
    const kinds = ["docs::user::cli", "docs::internal::cli", "docs::internal::module", "cli"];
    expect(kinds.map((kind) => uniqueKind(kinds, kind))).toEqual(["user::cli", "internal::cli", "module", "cli"]);
  });
});
