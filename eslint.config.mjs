import js from "@eslint/js";
import security from "eslint-plugin-security";
import tseslint from "typescript-eslint";

export default tseslint.config(
  {
    ignores: [
      "**/node_modules/**",
      "**/dist/**",
      "**/.next/**",
      "**/out/**",
      "**/target/**",
      "**/coverage/**",
      "**/playwright-report/**",
      "**/test-results/**",
      ".husky/**",
    ],
  },
  js.configs.recommended,
  security.configs.recommended,
  ...tseslint.configs.strictTypeChecked,
  {
    languageOptions: {
      parserOptions: {
        projectService: {
          allowDefaultProject: [
            "packages/*/tests/*.ts",
            "apps/*/tests/*.ts",
            "e2e/specs/*.ts",
          ],
          defaultProject: "tsconfig.base.json",
        },
        tsconfigRootDir: import.meta.dirname,
      },
    },
    rules: {
      "@typescript-eslint/no-explicit-any": "error",
      "no-restricted-properties": [
        "error",
        {
          object: "sql",
          property: "raw",
          message:
            "Raw SQL construction via sql.raw() is strictly forbidden. Use typed Drizzle ORM query builders.",
        },
      ],
      "no-restricted-syntax": [
        "error",
        {
          selector: "TaggedTemplateExpression[tag.name='sql']",
          message:
            "Raw SQL tagged templates (sql`...`) are strictly forbidden. Use typed Drizzle ORM query builders.",
        },
        {
          selector:
            "CallExpression[callee.property.name=/^(queryRaw|executeRaw|\\$queryRaw|\\$executeRaw)$/]",
          message:
            "Raw SQL execution helpers are strictly forbidden. Use typed Drizzle ORM query builders.",
        },
      ],
    },
  },
  {
    files: ["**/*.{js,mjs,cjs}"],
    ...tseslint.configs.disableTypeChecked,
  },
);
