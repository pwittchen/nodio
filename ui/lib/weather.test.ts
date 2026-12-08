import { describe, expect, it } from "vitest";
import { condition, degrees, usesFahrenheit } from "./weather";

describe("weather", () => {
  it("maps WMO codes to conditions", () => {
    expect(condition(0, true)).toEqual({ label: "Clear", icon: "sun" });
    expect(condition(0, false).icon).toBe("moon");
    expect(condition(2, false).icon).toBe("cloudMoon");
    expect(condition(63, true)).toEqual({ label: "Rain", icon: "rain" });
    expect(condition(67, true).label).toBe("Freezing rain");
    expect(condition(75, true).icon).toBe("snow");
    expect(condition(96, true).icon).toBe("storm");
    expect(condition(999, true).icon).toBe("cloud");
  });

  it("picks the unit from the locale", () => {
    expect(usesFahrenheit("en-US")).toBe(true);
    expect(usesFahrenheit("en")).toBe(true);
    expect(usesFahrenheit("en-GB")).toBe(false);
    expect(usesFahrenheit("pl-PL")).toBe(false);
  });

  it("formats rounded degrees", () => {
    expect(degrees(17.6, false)).toBe("18°");
    expect(degrees(-0.3, false)).toBe("0°");
    expect(degrees(20, true)).toBe("68°");
  });
});
