# Sprint 2 Handoff — 2C UI Domain Composites

- **Package**: `@databuddy/ui` (`packages/ui`) synced 1:1 with Figma (`fileKey: I0pumVKkJMeOJ5Oh7OkWsE`)
- **Guardrails**: Light Mode ONLY, solid 4-color palette (Cream/Teal/Orange/Gold), zero CSS/SVG gradients, `lucide-react` icons only, zero emojis, zero unasked fluff.

## Created / Updated Files

- `packages/ui/src/composites/`: `CreditBalancePill.tsx`, `SidebarNav.tsx`, `DataTable.tsx`, `StatMetricCard.tsx`, `FileDropzone.tsx`, `SolidBarChart.tsx`, `CorrelationMatrix.tsx`, `DiffPreviewTable.tsx`, `AgentMessageBubble.tsx`, `ToolCallChip.tsx`
- `packages/ui/src/index.ts`: Appended all 10 composite + type exports (preserved all existing token & primitive exports)
- `packages/ui/tests/composites.test.tsx`: Added 10 composite behavioral, a11y, and CSS/SVG guardrail tests
- `packages/ui/tests/tokens-guardrails.test.tsx`: Extended source allowlist to include all 10 composite files

## Exported Composite APIs

- `CreditBalancePill`, `CreditBalancePillProps`
- `SidebarNav`, `SIDEBAR_NAV_ITEMS`, `SidebarNavTab`, `SidebarNavItem`, `SidebarNavLinkRenderProps`, `SidebarNavProps` (strictly 3 tabs: `Agent`, `Upload / Connect`, `Statistics`; Next.js `renderLink` hook; minimal footer)
- `DataTable<T>`, `DataTableColumn<T>`, `DataTableAlign`, `DataTableProps<T>`
- `StatMetricCard`, `StatMetricBadge`, `StatMetricCardProps`
- `FileDropzone`, `FileDropzoneProps` (`.csv`/`.parquet` + `maxBytes` validation, drag-and-drop, loading/error states)
- `SolidBarChart`, `SolidBarChartDatum`, `SolidBarTone`, `SolidBarChartOrientation`, `SolidBarChartProps` (pure solid SVG)
- `CorrelationMatrix`, `CorrelationPair`, `CorrelationMatrixProps` (discrete solid thresholds, `toFixed(2)` / `N/A`)
- `DiffPreviewTable`, `DiffPreviewRow`, `DiffPreviewTableProps` (Raw vs. Cleaned, Solid Gold diff highlights)
- `AgentMessageBubble`, `AgentMessageRole`, `AgentMessageBubbleProps` | `ToolCallChip`, `ToolCallStatus`, `ToolCallChipProps`

## Verification Results

- `pnpm --filter @databuddy/ui build`: **PASS**
- `pnpm typecheck && pnpm lint && pnpm format:check`: **PASS**
- `pnpm --filter @databuddy/ui test`: **PASS** (3 test files, 27 tests passed)
- `pnpm exec publint packages/ui && pnpm exec attw --pack packages/ui --profile esm-only`: **PASS**
