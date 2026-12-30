import { cleanup, fireEvent, render } from '@testing-library/react';
import React from 'react';
import { afterEach, expect, test, vi } from 'vitest';
import { Checkbox } from '../Checkbox';

afterEach(cleanup);

test('renders checkbox with correct aria attributes', () => {
  const TestComponent = () => {
    const [checked, setChecked] = React.useState(false);
    return (
      <Checkbox
        checked={checked}
        onChange={setChecked}
        label="Test Label"
        aria-label="Custom ARIA"
      />
    );
  };

  const result = render(<TestComponent />);

  const div = result.container.querySelector('div') as HTMLElement;

  expect(div.getAttribute('role')).toBe('checkbox');
  expect(div.getAttribute('aria-checked')).toBe('false');
  expect(div.getAttribute('aria-label')).toBe('Custom ARIA');
  expect(div.getAttribute('tabindex')).toBe('0');
});

test('supports checked, indeterminate, and disabled states', () => {
  const onChange = vi.fn();
  const { container, rerender } = render(
    <Checkbox checked indeterminate onChange={onChange} label="Partial" />
  );
  const root = container.querySelector('[role="checkbox"]') as HTMLElement;
  const box = container.querySelector('.sona-checkbox-box') as HTMLElement;
  expect(root.getAttribute('aria-checked')).toBe('mixed');
  expect(box.classList.contains('is-indeterminate')).toBe(true);

  rerender(<Checkbox checked onChange={onChange} label="Checked" />);
  expect(root.getAttribute('aria-checked')).toBe('true');
  expect(box.classList.contains('is-checked')).toBe(true);

  rerender(<Checkbox checked={false} disabled onChange={onChange} label="Disabled" />);
  expect(root.getAttribute('aria-disabled')).toBe('true');
  expect(root.getAttribute('tabindex')).toBe('-1');
  fireEvent.click(root);
  fireEvent.keyDown(root, { key: 'Enter' });
  fireEvent.keyDown(root, { key: ' ' });
  expect(onChange).not.toHaveBeenCalled();
});

test('supports keyboard toggle and clicking from indeterminate state', () => {
  const onChange = vi.fn();
  const { container, rerender } = render(
    <Checkbox checked={false} onChange={onChange} label="Keyboard" />
  );
  const root = container.querySelector('[role="checkbox"]') as HTMLElement;

  fireEvent.keyDown(root, { key: 'Enter' });
  expect(onChange).toHaveBeenLastCalledWith(true);

  fireEvent.keyDown(root, { key: ' ' });
  expect(onChange).toHaveBeenLastCalledWith(true);

  rerender(<Checkbox checked onChange={onChange} label="Checked Keyboard" />);
  fireEvent.keyDown(root, { key: 'Enter' });
  expect(onChange).toHaveBeenLastCalledWith(false);
  fireEvent.keyDown(root, { key: ' ' });
  expect(onChange).toHaveBeenLastCalledWith(false);

  rerender(<Checkbox checked={false} indeterminate onChange={onChange} label="Mixed" />);
  fireEvent.click(root);
  expect(onChange).toHaveBeenLastCalledWith(true);
});
