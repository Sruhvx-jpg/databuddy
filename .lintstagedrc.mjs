export default {
  "*.{ts,tsx,mts,cts}": ["eslint --max-warnings=0", "prettier --check"],
  "*.{json,md,yml,yaml,mjs,js}": ["prettier --check"],
  "*.rs": () => "cargo fmt --all -- --check",
};
