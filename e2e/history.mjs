// Same file in Lynx and Serval. Whether a history can have come from what was asked, when much was asked at once.

/**
 * What does not fit, if anything. `values`: first one, then what each step made of it. `by`: who made each step. `ops`: changes that
 * were asked for: { value, by, start, end, ok }. Each step needs a change of its own, in an order that could have been: none that had
 * ended before one of an earlier step began. Whoever was told that theirs is made, and is no step, asked for what was there already.
 */
export function misfit(values, by, ops) {
  // of several that could have made a step, wrong one may be missing at a later step: so other choices are tried, those first that
  // somebody was told of, and that ended first
  const inOrder = [...ops].sort((a, b) => Boolean(b.ok) - Boolean(a.ok) || a.end - b.end);
  const wasThere = (op, made) => values.some((value, i) => value === op.value && (made[i - 1]?.start ?? 0) <= op.end && (made[i]?.end ?? Infinity) >= op.start);
  let furthest = 0, lost, tries = 20_000;
  const fits = (made, latest) => {
    const step = made.length;
    furthest = Math.max(furthest, step);
    if (step === by.length) {
      const without = ops.find((op) => op.ok && !made.includes(op) && !wasThere(op, made));
      lost ??= without;
      return !without;
    }
    return inOrder.some((op) => op.value === values[step + 1] && op.by === by[step] && op.end >= latest && !made.includes(op) && tries-- > 0 && fits([...made, op], Math.max(latest, op.start)));
  };
  if (fits([], 0)) return undefined;
  return lost ? { lost } : { step: furthest };
}
