// WMO weather interpretation codes (Open-Meteo) → a label and an icon for the Weather widget.

import type { IconName } from "./icons";

export interface Condition {
  label: string;
  icon: IconName;
}

export function condition(code: number, isDay: boolean): Condition {
  if (code === 0) return { label: "Clear", icon: isDay ? "sun" : "moon" };
  if (code === 1) return { label: "Mostly clear", icon: isDay ? "sun" : "moon" };
  if (code === 2) return { label: "Partly cloudy", icon: isDay ? "cloudSun" : "cloudMoon" };
  if (code === 3) return { label: "Overcast", icon: "cloud" };
  if (code === 45 || code === 48) return { label: "Fog", icon: "fog" };
  if (code >= 51 && code <= 57) return { label: "Drizzle", icon: "drizzle" };
  if (code >= 61 && code <= 67) return { label: code >= 66 ? "Freezing rain" : "Rain", icon: "rain" };
  if (code >= 71 && code <= 77) return { label: "Snow", icon: "snow" };
  if (code >= 80 && code <= 82) return { label: "Showers", icon: "rain" };
  if (code === 85 || code === 86) return { label: "Snow showers", icon: "snow" };
  if (code >= 95 && code <= 99) return { label: "Thunderstorm", icon: "storm" };
  return { label: "Cloudy", icon: "cloud" };
}

/** Regions that use Fahrenheit. */
const FAHRENHEIT = new Set(["US", "LR", "MM", "BS", "BZ", "KY", "PW", "FM", "MH"]);

export function usesFahrenheit(locale: string): boolean {
  try {
    const region = new Intl.Locale(locale).maximize().region;
    return region !== undefined && FAHRENHEIT.has(region);
  } catch {
    return false;
  }
}

/** Rounded temperature, e.g. "18°", from °C in the given unit. */
export function degrees(celsius: number, fahrenheit: boolean): string {
  const v = Math.round(fahrenheit ? (celsius * 9) / 5 + 32 : celsius);
  return `${Object.is(v, -0) ? 0 : v}°`;
}
