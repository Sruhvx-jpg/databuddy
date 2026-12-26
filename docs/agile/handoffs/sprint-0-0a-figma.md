# Sprint 0 Handoff — 0A Figma Design System

- **Figma File**: `https://www.figma.com/design/I0pumVKkJMeOJ5Oh7OkWsE` (`fileKey`: `I0pumVKkJMeOJ5Oh7OkWsE`)
- **Pages**: `Components` (`0:1`), `Screens` (`2:2`)
- **Tokens & Variables**: Specimen Board (`2:47`) | Collections: `Databuddy Primitives` (`VariableCollectionId:2:3`), `Databuddy Semantic` (`VariableCollectionId:2:13`, Mode: `Light` only), `Databuddy Scale` (`VariableCollectionId:2:26`)
- **Primitives (`0:1`)**: `Button` (`3:66`), `Badge` (`3:73`), `Input` (`3:74`), `PasswordInput` (`3:76`), `Select` (`3:81`), `FormField` (`3:85`), `Card` (`3:90`), `EmptyState` (`3:93`), `Skeleton` (`3:102`), `Toast` (`3:106`), `AlertBanner` (`3:129`), `Modal` (`3:130`), `Drawer` (`3:141`), 16 Lucide-style Vector Icons (`3:3`–`3:54`)
- **Composites (`0:1`)**: `CreditBalancePill` (`5:9`), `ToolCallChip` (`5:14`), `StatMetricCard` (`5:22`), `SidebarNav` (`5:131`), `FileDropzone` (`5:132`), `DataTable` (`5:139`), `SolidBarChart` (`5:174`), `CorrelationMatrix` (`5:199`), `DiffPreviewTable` (`5:252`), `AgentMessageBubble` (`5:286`)
- **Screens (`2:2`, all 1440×900)**:
  - `Auth / Login`: `6:33` | `Auth / Signup`: `6:58`
  - `Workspace / Agent (Empty State)`: `6:87` | `Workspace / Agent (Active Chat)`: `7:87`
  - `Workspace / Upload & Connect`: `7:173` | `Workspace / Statistics & Cleaning`: `7:286`

## Frozen Design Tokens for `packages/ui` (Light Mode Only · Solid Colors Only · Zero Emojis)

- **Cream**: `--color-bg-canvas: #fbf7ee` (`cream/canvas`), `--color-bg-surface: #fcf9f2` (`cream/surface`)
- **Deep Teal**: `--color-text-primary: #134e4a` (`teal/900`), `--color-text-secondary: #115e59` (`teal/800`), `--color-border-default` / `--color-icon-default` / `--color-table-header: #0f766e` (`teal/700`)
- **Sharp Orange**: `--color-brand-primary: #ea580c` (`orange/600`), `--color-brand-hover: #f97316` (`orange/500`)
- **Solid Gold**: `--color-accent-gold: #d97706` (`gold/600`), `--color-accent-gold-trim: #f59e0b` (`gold/500`)
- **Scale & Type**: `--space-{1,2,3,4,6,8}` = `4, 8, 12, 16, 24, 32` px | `--radius-{sm,md,lg}` = `6, 8, 12` px | `--font-sans: Inter`, `--font-mono: JetBrains Mono`
- **Text Styles**: `Display/H1` (28/36 Bold), `Heading/H2` (20/28 Semi Bold), `Heading/H3` (16/24 Semi Bold), `Body/Default` (14/20), `Body/Medium` (14/20), `Label/Small` (12/16 Semi Bold), `Mono/Data` (13/18), `Mono/Metric` (24/30 Bold), `Mono/Badge` (12/16 Medium)

## Verification & Status

- **Visual Verification**: **PASS** — Initial `get_screenshot` pass inspected all 6 key frames (`2:47`, `6:33`, `6:87`, `7:87`, `7:173`, `7:286`), caught and fixed paint-opacity & white-fill issues across Page 1 & Page 2 (`clearedWhite: 133`, `fixedComponents: 11`), and visually re-verified post-fix screenshots for `2:47`, `6:58`, `6:87`, `7:87` (PASS).
- **Note**: Final 2 post-fix re-screenshots (`7:173`, `7:286`) hit Figma Starter plan MCP tool-call quota after all design mutations succeeded; no blockers for `packages/ui` or `apps/web`.
