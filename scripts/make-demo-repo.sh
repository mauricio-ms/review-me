#!/usr/bin/env bash
# The repository the README's demo reviews (scripts/record-demo.mjs): a small
# TypeScript checkout service on `master`, and an agent's branch, checked out and
# clean, that adds discount codes in three commits — with a bug worth a note.
#
#   scripts/make-demo-repo.sh <dir>     # <dir> must not exist yet
set -euo pipefail

dir=${1:?usage: make-demo-repo.sh <dir>}
if [ -e "$dir" ]; then
  echo "$dir already exists" >&2
  exit 1
fi
mkdir -p "$dir"
cd "$dir"

# Local identity and settings only: nothing here reads or writes the user's Git config.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
git init --quiet --initial-branch=master
git config commit.gpgsign false

commit() { # commit <author> <email> <when> <message...>
  local name=$1 email=$2 when=$3
  shift 3
  local date
  date=$(date -R -d "$when")
  git add -A
  GIT_AUTHOR_NAME=$name GIT_AUTHOR_EMAIL=$email GIT_AUTHOR_DATE=$date \
    GIT_COMMITTER_NAME=$name GIT_COMMITTER_EMAIL=$email GIT_COMMITTER_DATE=$date \
    git commit --quiet "$@"
}
human() { commit "Sam Rivera" "sam@example.com" "$@"; }
agent() { commit "Coding Agent" "agent@example.com" "$@"; }

mkdir -p src test

cat > package.json <<'EOF'
{
  "name": "shop-checkout",
  "version": "1.4.0",
  "private": true,
  "type": "module",
  "scripts": {
    "test": "vitest run"
  },
  "devDependencies": {
    "typescript": "^5.6.0",
    "vitest": "^2.1.0"
  }
}
EOF

cat > tsconfig.json <<'EOF'
{
  "compilerOptions": {
    "target": "ES2022",
    "module": "ESNext",
    "moduleResolution": "Bundler",
    "strict": true
  },
  "include": ["src", "test"]
}
EOF

cat > README.md <<'EOF'
# shop-checkout

Cart totals, taxes and receipts for the shop.

## Usage

```ts
const receipt = checkout(cart);
console.log(renderReceipt(receipt));
```

Amounts are integer cents throughout; `formatCents` turns them into dollars.
EOF

cat > src/money.ts <<'EOF'
/** An amount of money in cents, so sums never pick up floating-point drift. */
export type Cents = number;

export function cents(dollars: number): Cents {
  return Math.round(dollars * 100);
}

export function formatCents(value: Cents, currency = "USD"): string {
  return new Intl.NumberFormat("en-US", { style: "currency", currency }).format(value / 100);
}
EOF

cat > src/cart.ts <<'EOF'
import type { Cents } from "./money";

export interface CartItem {
  sku: string;
  name: string;
  unitPrice: Cents;
  quantity: number;
}

export interface Cart {
  id: string;
  items: CartItem[];
}

export function subtotal(cart: Cart): Cents {
  return cart.items.reduce((sum, item) => sum + item.unitPrice * item.quantity, 0);
}
EOF

cat > src/checkout.ts <<'EOF'
import { subtotal, type Cart } from "./cart";
import type { Cents } from "./money";

/** Sales tax, charged on what the customer pays for the goods. */
const TAX_RATE = 0.08;

export interface Receipt {
  cartId: string;
  subtotal: Cents;
  tax: Cents;
  total: Cents;
}

export function checkout(cart: Cart): Receipt {
  if (cart.items.length === 0) {
    throw new Error(`cart ${cart.id} is empty`);
  }
  const sub = subtotal(cart);
  const tax = Math.round(sub * TAX_RATE);
  return { cartId: cart.id, subtotal: sub, tax, total: sub + tax };
}
EOF

cat > src/receipt.ts <<'EOF'
import type { Receipt } from "./checkout";
import { formatCents } from "./money";

const WIDTH = 32;

function line(label: string, amount: string): string {
  return label + amount.padStart(WIDTH - label.length);
}

export function renderReceipt(receipt: Receipt): string {
  return [
    line("Subtotal", formatCents(receipt.subtotal)),
    line("Tax", formatCents(receipt.tax)),
    "-".repeat(WIDTH),
    line("Total", formatCents(receipt.total)),
  ].join("\n");
}
EOF

cat > test/checkout.test.ts <<'EOF'
import { describe, expect, it } from "vitest";
import { checkout } from "../src/checkout";

describe("checkout", () => {
  it("adds tax to the subtotal", () => {
    const receipt = checkout({
      id: "c-1",
      items: [{ sku: "mug", name: "Mug", unitPrice: 1200, quantity: 2 }],
    });
    expect(receipt).toMatchObject({ subtotal: 2400, tax: 192, total: 2592 });
  });

  it("refuses an empty cart", () => {
    expect(() => checkout({ id: "c-2", items: [] })).toThrow("empty");
  });
});
EOF

human "-9 days" -m "Start the checkout service"

cat >> README.md <<'EOF'

## Testing

```sh
npm test
```
EOF
human "-6 days" -m "Document how to run the tests"

# --- The agent's branch -------------------------------------------------------------
git switch --quiet -c agent/discount-codes

cat > src/discounts.ts <<'EOF'
import type { Cents } from "./money";

/** A code the customer types at checkout, and what it takes off. */
export type Discount =
  | { kind: "percent"; code: string; percent: number }
  | { kind: "fixed"; code: string; amount: Cents };

const CODES: Record<string, Discount> = {
  WELCOME10: { kind: "percent", code: "WELCOME10", percent: 10 },
  SPRING25: { kind: "percent", code: "SPRING25", percent: 25 },
  FIVEOFF: { kind: "fixed", code: "FIVEOFF", amount: 500 },
};

/** The discount `code` names, ignoring case and surrounding spaces. */
export function findDiscount(code: string): Discount | undefined {
  return CODES[code.trim().toUpperCase()];
}

/** How much `discount` takes off `subtotal`. */
export function discountAmount(discount: Discount, subtotal: Cents): Cents {
  switch (discount.kind) {
    case "percent":
      return Math.round((subtotal * discount.percent) / 100);
    case "fixed":
      return discount.amount;
  }
}
EOF
agent "-52 minutes" -m "Add discount codes" \
  -m "A code takes either a percentage or a fixed amount off the subtotal. Codes are matched case-insensitively."

cat > src/checkout.ts <<'EOF'
import { subtotal, type Cart } from "./cart";
import { discountAmount, findDiscount } from "./discounts";
import type { Cents } from "./money";

/** Sales tax, charged on what the customer pays for the goods. */
const TAX_RATE = 0.08;

export interface Receipt {
  cartId: string;
  subtotal: Cents;
  discount: Cents;
  tax: Cents;
  total: Cents;
}

export function checkout(cart: Cart, code?: string): Receipt {
  if (cart.items.length === 0) {
    throw new Error(`cart ${cart.id} is empty`);
  }
  const sub = subtotal(cart);
  const discount = discountFor(code, sub);
  const tax = Math.round(sub * TAX_RATE);
  return { cartId: cart.id, subtotal: sub, discount, tax, total: sub - discount + tax };
}

function discountFor(code: string | undefined, sub: Cents): Cents {
  const found = code ? findDiscount(code) : undefined;
  return found ? discountAmount(found, sub) : 0;
}
EOF

cat > src/receipt.ts <<'EOF'
import type { Receipt } from "./checkout";
import { formatCents } from "./money";

const WIDTH = 32;

function line(label: string, amount: string): string {
  return label + amount.padStart(WIDTH - label.length);
}

export function renderReceipt(receipt: Receipt): string {
  const lines = [line("Subtotal", formatCents(receipt.subtotal))];
  if (receipt.discount > 0) {
    lines.push(line("Discount", `-${formatCents(receipt.discount)}`));
  }
  lines.push(
    line("Tax", formatCents(receipt.tax)),
    "-".repeat(WIDTH),
    line("Total", formatCents(receipt.total)),
  );
  return lines.join("\n");
}
EOF

python3 - <<'EOF'
from pathlib import Path
readme = Path("README.md")
text = readme.read_text()
section = """
## Discount codes

Pass a code to `checkout` to take it off the subtotal:

```ts
const receipt = checkout(cart, "WELCOME10");
```

Codes are case-insensitive; an unknown code is ignored.
"""
readme.write_text(text.replace("\n## Testing", section + "\n## Testing"))
EOF
agent "-37 minutes" -m "Apply discount codes at checkout" \
  -m "checkout() takes an optional code, and the receipt shows the discount on a line of its own."

cat > test/discounts.test.ts <<'EOF'
import { describe, expect, it } from "vitest";
import type { Cart } from "../src/cart";
import { checkout } from "../src/checkout";

const cart: Cart = {
  id: "c-1",
  items: [{ sku: "mug", name: "Mug", unitPrice: 1200, quantity: 2 }],
};

describe("discount codes", () => {
  it("takes a percentage off the subtotal", () => {
    expect(checkout(cart, "welcome10").discount).toBe(240);
  });

  it("takes a fixed amount off the subtotal", () => {
    expect(checkout(cart, "FIVEOFF").discount).toBe(500);
  });

  it("ignores an unknown code", () => {
    expect(checkout(cart, "NOPE").discount).toBe(0);
  });
});
EOF
agent "-21 minutes" -m "Test discount codes"

git log --oneline --all --graph
