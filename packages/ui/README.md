# @databuddy/ui

`@databuddy/ui` provides shared React components and light-mode design tokens (visual constants for color, gap, radius, and font) for Databuddy web interfaces. It requires `react` and `react-dom` version 18 or 19 as peer dependencies.

## Exports

- `tokens` and `./tokens.css`: Exports `DATABUDDY_TOKENS` and CSS custom properties (reusable style variables) for cream, teal, orange, and gold themes.
- `primitives`: Exports `Button`, `Input`, `PasswordInput`, `Select`, `FormField`, `Card`, `Badge`, `Modal`, `Drawer`, `Tabs`, `EmptyState`, `Skeleton`, `AlertBanner`, and `Toast`.
- `composites`: Exports `CreditBalancePill`, `SidebarNav`, `DataTable`, `StatMetricCard`, `FileDropzone`, `SolidBarChart`, `CorrelationMatrix`, `DiffPreviewTable`, `AgentMessageBubble`, and `ToolCallChip`.

## Usage

Import `@databuddy/ui/tokens.css` once at the application root, then render components from `@databuddy/ui`.

```tsx
import "@databuddy/ui/tokens.css";
import { Button, CreditBalancePill } from "@databuddy/ui";

export function HeaderActions() {
  return (
    <div>
      <CreditBalancePill credits={100} />
      <Button variant="primary">Run query</Button>
    </div>
  );
}
```

## Verification

Run the package checks from the repository root.

```bash
pnpm --filter @databuddy/ui typecheck
pnpm --filter @databuddy/ui test
pnpm --filter @databuddy/ui build
```
