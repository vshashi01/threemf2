// The units that 3MF files can have, and the one that the page uses for all lengths.

const UNITS = {
  micron: { symbol: "µm", millimeters: 0.001 },
  millimeter: { symbol: "mm", millimeters: 1 },
  centimeter: { symbol: "cm", millimeters: 10 },
  inch: { symbol: "in", millimeters: 25.4 },
  foot: { symbol: "ft", millimeters: 304.8 },
  meter: { symbol: "m", millimeters: 1000 },
};

// So that conversions leave no digits like those of 25.400000000000002
const round = (value) => Number(value.toPrecision(12));

/// Returns how to show the lengths of a file: its unit, and the name of the one to use or nothing for the same.
export function createUnit(fileName, name) {
  const file = UNITS[fileName];
  const { symbol, millimeters } = UNITS[name] ?? file;
  const isSame = millimeters === file.millimeters;
  // Every unit shows about a tenth of a micron. The GPU has no more than 7 digits
  const digits = Math.round(4 + Math.log10(millimeters));
  return {
    symbol,
    /// The size of the unit in the one of the file.
    size: millimeters / file.millimeters,
    millimeters,
    /// Converts a length of the file, to 8 digits.
    fromFile: (value) => (isSame ? value : Number(((value * file.millimeters) / millimeters).toPrecision(8))),
    /// Converts a length to the unit of the file.
    toFile: (value) => (isSame ? value : round((value * millimeters) / file.millimeters)),
    /// Returns a length of the file as text, without the symbol.
    format: (value) => {
      const length = (value * file.millimeters) / millimeters;
      return Number(Number(length.toPrecision(7)).toFixed(digits)).toLocaleString("en", {
        maximumFractionDigits: digits,
        useGrouping: false,
      });
    },
  };
}
