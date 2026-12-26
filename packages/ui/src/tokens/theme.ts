export const DATABUDDY_TOKENS = {
  colors: {
    cream: {
      canvas: "#fbf7ee",
      surface: "#fcf9f2",
    },
    teal: {
      900: "#134e4a",
      800: "#115e59",
      700: "#0f766e",
    },
    orange: {
      600: "#ea580c",
      500: "#f97316",
    },
    gold: {
      600: "#d97706",
      500: "#f59e0b",
    },
    semantic: {
      bgCanvas: "#fbf7ee",
      bgSurface: "#fcf9f2",
      textPrimary: "#134e4a",
      textSecondary: "#115e59",
      borderDefault: "#0f766e",
      iconDefault: "#0f766e",
      tableHeader: "#0f766e",
      brandPrimary: "#ea580c",
      brandHover: "#f97316",
      accentGold: "#d97706",
      accentGoldTrim: "#f59e0b",
    },
  },
  spacing: {
    1: "4px",
    2: "8px",
    3: "12px",
    4: "16px",
    6: "24px",
    8: "32px",
  },
  radius: {
    sm: "6px",
    md: "8px",
    lg: "12px",
  },
  typography: {
    fontFamily: {
      sans: '"Inter", ui-sans-serif, system-ui, -apple-system, sans-serif',
      mono: '"JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, monospace',
    },
    styles: {
      displayH1: {
        fontSize: "28px",
        lineHeight: "36px",
        fontWeight: 700,
      },
      headingH2: {
        fontSize: "20px",
        lineHeight: "28px",
        fontWeight: 600,
      },
      headingH3: {
        fontSize: "16px",
        lineHeight: "24px",
        fontWeight: 600,
      },
      bodyDefault: {
        fontSize: "14px",
        lineHeight: "20px",
        fontWeight: 400,
      },
      bodyMedium: {
        fontSize: "14px",
        lineHeight: "20px",
        fontWeight: 500,
      },
      labelSmall: {
        fontSize: "12px",
        lineHeight: "16px",
        fontWeight: 600,
      },
      monoData: {
        fontSize: "13px",
        lineHeight: "18px",
        fontWeight: 400,
      },
      monoMetric: {
        fontSize: "24px",
        lineHeight: "30px",
        fontWeight: 700,
      },
      monoBadge: {
        fontSize: "12px",
        lineHeight: "16px",
        fontWeight: 500,
      },
    },
  },
} as const;

export type DatabuddyTokens = typeof DATABUDDY_TOKENS;
