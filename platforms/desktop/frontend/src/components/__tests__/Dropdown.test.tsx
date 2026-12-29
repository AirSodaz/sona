import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { Dropdown } from '../Dropdown';

describe('Dropdown', () => {
  const mockOnChange = vi.fn();
  const options = [
    { value: 'option1', label: 'Option 1' },
    { value: 'option2', label: 'Option 2' },
    { value: 'option3', label: 'Option 3' },
  ];

  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('renders the dropdown with placeholder or value', () => {
    const { rerender } = render(
      <Dropdown value="" onChange={mockOnChange} options={options} placeholder="Select something" />
    );
    screen.getByText('Select something');

    rerender(<Dropdown value="option1" onChange={mockOnChange} options={options} />);
    screen.getByText('Option 1');
  });

  it('opens menu when clicked', () => {
    render(<Dropdown value="" onChange={mockOnChange} options={options} />);
    const trigger = screen.getByRole('button', { expanded: false });
    fireEvent.click(trigger);

    screen.getByRole('listbox');
    expect(screen.getAllByRole('option')).toHaveLength(3);
  });

  it('selects an option when clicked', () => {
    render(<Dropdown value="" onChange={mockOnChange} options={options} />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));
    fireEvent.click(screen.getByText('Option 2'));

    expect(mockOnChange).toHaveBeenCalledWith('option2');
  });

  it('renders grouped options with section headers', () => {
    const groupedOptions = [
      { value: 'auto', label: 'Auto' },
      { value: 'gh-direct', label: 'Direct', group: 'GitHub' },
      { value: 'gh-proxy', label: 'Proxy', group: 'GitHub' },
      { value: 'hf-mirror', label: 'HF Mirror', group: 'Hugging Face' },
    ];

    render(<Dropdown value="auto" onChange={mockOnChange} options={groupedOptions} />);

    fireEvent.click(screen.getByRole('button', { expanded: false }));

    expect(screen.getByText('GitHub').classList.contains('dropdown-group-header')).toBe(true);
    expect(screen.getByText('Hugging Face').classList.contains('dropdown-group-header')).toBe(true);
    expect(screen.getAllByRole('option')).toHaveLength(4);

    fireEvent.click(screen.getByRole('option', { name: 'HF Mirror' }));
    expect(mockOnChange).toHaveBeenCalledWith('hf-mirror');
  });

  it('renders a checkmark icon inside the selected option', () => {
    render(<Dropdown value="option2" onChange={mockOnChange} options={options} />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    const selected = screen.getByRole('option', { name: 'Option 2' });
    expect(selected.getAttribute('aria-selected')).toBe('true');
    expect(selected.querySelector('.dropdown-item-check')).not.toBeNull();

    const unselected = screen.getByRole('option', { name: 'Option 1' });
    expect(unselected.querySelector('.dropdown-item-check')).toBeNull();
  });

  describe('Keyboard Navigation (options.length <= 10)', () => {
    it('focuses first item or selected item when opened via keyboard', async () => {
      render(<Dropdown value="" onChange={mockOnChange} options={options} />);
      const trigger = screen.getByRole('button', { expanded: false });
      fireEvent.click(trigger); // Simulate opening

      const optionsList = screen.getAllByRole('option');
      await waitFor(() => {
        expect(document.activeElement).toBe(optionsList[0]);
      });
    });

    it('navigates with arrow keys', async () => {
      render(<Dropdown value="" onChange={mockOnChange} options={options} />);
      const trigger = screen.getByRole('button', { expanded: false });
      fireEvent.click(trigger);

      const optionsList = screen.getAllByRole('option');

      // Wait for initial focus
      await waitFor(() => {
        expect(document.activeElement).toBe(optionsList[0]);
      });

      // Simulate ArrowDown on the container or current focus
      fireEvent.keyDown(optionsList[0], { key: 'ArrowDown', bubbles: true });

      // This expects focus to move to second item
      expect(document.activeElement).toBe(optionsList[1]);
    });

    it('closes on Escape and returns focus to trigger', async () => {
      render(<Dropdown value="" onChange={mockOnChange} options={options} />);
      const trigger = screen.getByRole('button', { expanded: false });
      trigger.focus();
      fireEvent.click(trigger);

      screen.getByRole('listbox');

      // Press Escape
      const optionsList = screen.getAllByRole('option');
      fireEvent.keyDown(optionsList[0] || trigger, { key: 'Escape', bubbles: true });

      expect(screen.queryByRole('listbox')).toBeNull();
      expect(document.activeElement).toBe(trigger);
    });
  });

  describe('Search and Keyboard Loops (options.length > 10)', () => {
    const largeOptions = Array.from({ length: 12 }, (_, i) => ({
      value: `opt${i + 1}`,
      label: `Language Option ${i + 1}`,
    }));

    it('shows search input when options > 10', () => {
      render(<Dropdown value="" onChange={mockOnChange} options={largeOptions} />);
      const trigger = screen.getByRole('button', { expanded: false });
      fireEvent.click(trigger);

      const searchInput = screen.getByPlaceholderText('Search...');
      expect(searchInput).toBeDefined();
    });

    it('filters options dynamically by label and value', async () => {
      render(<Dropdown value="" onChange={mockOnChange} options={largeOptions} />);
      const trigger = screen.getByRole('button', { expanded: false });
      fireEvent.click(trigger);

      const searchInput = screen.getByPlaceholderText('Search...');
      fireEvent.change(searchInput, { target: { value: 'Option 10' } });

      // Only option 10 should be visible
      const visibleOptions = screen.getAllByRole('option');
      expect(visibleOptions).toHaveLength(1);
      expect(visibleOptions[0].textContent).toContain('Language Option 10');
    });

    it('renders empty state when search matches no options', () => {
      render(<Dropdown value="" onChange={mockOnChange} options={largeOptions} />);
      fireEvent.click(screen.getByRole('button', { expanded: false }));

      const searchInput = screen.getByPlaceholderText('Search...');
      fireEvent.change(searchInput, { target: { value: 'zzzz-no-match' } });

      expect(screen.queryAllByRole('option')).toHaveLength(0);
      expect(screen.getByRole('listbox').querySelector('.dropdown-empty')).not.toBeNull();

      // Clear search button inside empty state restores all options and refocuses the input
      const emptyClearBtn = screen
        .getByRole('listbox')
        .querySelector('.dropdown-empty-clear') as HTMLButtonElement;
      expect(emptyClearBtn).not.toBeNull();
      fireEvent.click(emptyClearBtn);
      expect(screen.getAllByRole('option')).toHaveLength(largeOptions.length);
      expect(document.activeElement).toBe(searchInput);
    });

    it('matches options by description and group and separates search from scroll area', () => {
      const richOptions = Array.from({ length: 12 }, (_, i) => ({
        value: `item-${i + 1}`,
        label: `Item ${i + 1}`,
        description: i === 5 ? 'Whisper turbo engine' : undefined,
        group: i < 6 ? 'Local' : 'Cloud',
      }));

      render(<Dropdown value="" onChange={mockOnChange} options={richOptions} />);
      fireEvent.click(screen.getByRole('button', { expanded: false }));

      const listbox = screen.getByRole('listbox');
      const searchWrapper = listbox.querySelector('.dropdown-search-wrapper');
      const scrollArea = listbox.querySelector('.dropdown-options-scroll');
      expect(searchWrapper).not.toBeNull();
      expect(scrollArea).not.toBeNull();
      expect(scrollArea?.contains(searchWrapper)).toBe(false);

      const searchInput = screen.getByPlaceholderText('Search...');
      fireEvent.change(searchInput, { target: { value: 'turbo' } });
      expect(screen.getAllByRole('option')).toHaveLength(1);
      expect(screen.getAllByRole('option')[0].textContent).toContain('Item 6');

      fireEvent.change(searchInput, { target: { value: 'cloud' } });
      expect(screen.getAllByRole('option')).toHaveLength(6);
    });

    it('resets search query when dropdown closes and opens again', async () => {
      render(<Dropdown value="" onChange={mockOnChange} options={largeOptions} />);
      const trigger = screen.getByRole('button', { expanded: false });
      fireEvent.click(trigger);

      const searchInput = screen.getByPlaceholderText('Search...');
      fireEvent.change(searchInput, { target: { value: 'Option 10' } });

      // Close by pressing Escape
      fireEvent.keyDown(searchInput, { key: 'Escape', bubbles: true });

      await waitFor(() => {
        expect(screen.queryByRole('listbox')).toBeNull();
      });

      // Reopen
      fireEvent.click(trigger);

      const newSearchInput = (await screen.findByPlaceholderText('Search...')) as HTMLInputElement;
      expect(newSearchInput.value).toBe('');
    });

    it('navigates keyboard focus loop correctly', async () => {
      render(<Dropdown value="" onChange={mockOnChange} options={largeOptions} />);
      const trigger = screen.getByRole('button', { expanded: false });
      fireEvent.click(trigger);

      const searchInput = screen.getByPlaceholderText('Search...');

      // Wait for initial focus on search input (since showSearch is true)
      await waitFor(() => {
        expect(document.activeElement).toBe(searchInput);
      });

      const visibleOptions = screen.getAllByRole('option');

      // Press ArrowDown on search input -> focuses first option item
      fireEvent.keyDown(searchInput, { key: 'ArrowDown', bubbles: true });
      expect(document.activeElement).toBe(visibleOptions[0]);

      // Press ArrowUp on first option item -> focuses search input
      fireEvent.keyDown(visibleOptions[0], { key: 'ArrowUp', bubbles: true });
      expect(document.activeElement).toBe(searchInput);

      // Navigate to last option item
      // Focus the last option button directly
      visibleOptions[visibleOptions.length - 1].focus();
      expect(document.activeElement).toBe(visibleOptions[visibleOptions.length - 1]);

      // Press ArrowDown on last option item -> loops focus back to search input
      fireEvent.keyDown(visibleOptions[visibleOptions.length - 1], {
        key: 'ArrowDown',
        bubbles: true,
      });
      expect(document.activeElement).toBe(searchInput);
    });

    it('redirects character typing back to search input and appends', async () => {
      render(<Dropdown value="" onChange={mockOnChange} options={largeOptions} />);
      const trigger = screen.getByRole('button', { expanded: false });
      fireEvent.click(trigger);

      const searchInput = screen.getByPlaceholderText('Search...') as HTMLInputElement;
      const visibleOptions = screen.getAllByRole('option');

      // Focus first item
      visibleOptions[0].focus();
      expect(document.activeElement).toBe(visibleOptions[0]);

      // Type character 'x'
      fireEvent.keyDown(visibleOptions[0], { key: 'x', bubbles: true });

      expect(document.activeElement).toBe(searchInput);
      expect(searchInput.value).toBe('x');
    });
  });

  describe('Scroll resilience and positioning', () => {
    const largeOptions = Array.from({ length: 12 }, (_, i) => ({
      value: `opt${i + 1}`,
      label: `Language Option ${i + 1}`,
    }));

    it('search input does not have native autofocus attribute', () => {
      render(<Dropdown value="" onChange={mockOnChange} options={largeOptions} />);
      const trigger = screen.getByRole('button', { expanded: false });
      fireEvent.click(trigger);

      const searchInput = screen.getByPlaceholderText('Search...');
      expect(searchInput.hasAttribute('autofocus')).toBe(false);
    });

    it('does not close on scroll event if trigger position has not moved', () => {
      render(<Dropdown value="" onChange={mockOnChange} options={largeOptions} />);
      const trigger = screen.getByRole('button', { expanded: false });
      fireEvent.click(trigger);

      expect(screen.getByRole('listbox')).toBeDefined();

      // Simulate a scroll event on window where trigger has not moved
      fireEvent.scroll(window);
      expect(screen.getByRole('listbox')).toBeDefined();
    });

    it('closes on scroll event if trigger position has moved', () => {
      const { container } = render(
        <Dropdown value="" onChange={mockOnChange} options={largeOptions} />
      );
      const trigger = screen.getByRole('button', { expanded: false });
      const dropdownContainer = container.querySelector('.dropdown-container') as HTMLElement;

      // Mock initial getBoundingClientRect
      let top = 100;
      vi.spyOn(dropdownContainer, 'getBoundingClientRect').mockImplementation(
        () =>
          ({
            top,
            bottom: top + 30,
            left: 50,
            right: 250,
            width: 200,
            height: 30,
          }) as DOMRect
      );

      fireEvent.click(trigger);
      expect(screen.getByRole('listbox')).toBeDefined();

      // Simulate container scrolling by changing the trigger's top coordinate
      top = 150;
      fireEvent.scroll(window);

      expect(screen.queryByRole('listbox')).toBeNull();
    });

    it('closes on click outside', () => {
      render(<Dropdown value="" onChange={mockOnChange} options={largeOptions} />);
      const trigger = screen.getByRole('button', { expanded: false });
      fireEvent.click(trigger);

      expect(screen.getByRole('listbox')).toBeDefined();

      fireEvent.mouseDown(document.body);
      expect(screen.queryByRole('listbox')).toBeNull();
    });
  });
});
