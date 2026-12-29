import React, { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useAnimatedPresence } from '../hooks/useAnimatedPresence';
import { lightTokens } from '../styles/tokens';
import { CheckIcon, ChevronDownIcon } from './Icons';
import { ModalPortal } from './ModalPortal';
import { SearchInput } from './ui/SearchInput';
import { Tooltip } from './ui/Tooltip';

export interface DropdownOption {
  value: string;
  label: React.ReactNode;
  description?: string;
  disabled?: boolean;
  ariaLabel?: string;
  style?: React.CSSProperties;
  /**
   * Display label of the section this option belongs to. Options sharing the
   * same group label render under one sticky-free heading; options without a
   * group render above grouped ones in list order.
   */
  group?: string;
}

interface DropdownProps {
  options: DropdownOption[];
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  className?: string;
  style?: React.CSSProperties;
  id?: string;
  disabled?: boolean;
  'aria-label'?: string;
}

export function Dropdown({
  options,
  value,
  onChange,
  placeholder = 'Select...',
  className = '',
  style,
  id,
  disabled = false,
  'aria-label': ariaLabel,
}: DropdownProps): React.JSX.Element {
  const [isOpen, setIsOpen] = useState(false);
  const { isRendered: isMenuRendered, isClosing: isMenuClosing } = useAnimatedPresence(isOpen, 110);
  const [position, setPosition] = useState<'bottom' | 'top'>('bottom');
  const [menuStyle, setMenuStyle] = useState<React.CSSProperties>({});
  const [searchQuery, setSearchQuery] = useState('');
  const [scrollEdges, setScrollEdges] = useState({ top: false, bottom: false });
  const dropdownRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const initialTriggerRectRef = useRef<DOMRect | null>(null);
  const { t } = useTranslation();

  const showSearch = options.length > 10;
  const selectedOption = options.find((opt) => opt.value === value);

  const updateScrollEdges = useCallback(() => {
    const el = scrollRef.current;
    if (!el) {
      setScrollEdges({ top: false, bottom: false });
      return;
    }
    const top = el.scrollTop > 2;
    const bottom = el.scrollTop + el.clientHeight < el.scrollHeight - 2;
    setScrollEdges((prev) => (prev.top === top && prev.bottom === bottom ? prev : { top, bottom }));
  }, []);

  const calculatePosition = useCallback((): {
    position: 'bottom' | 'top';
    style: React.CSSProperties;
  } | null => {
    if (!dropdownRef.current) return null;
    const rect = dropdownRef.current.getBoundingClientRect();
    const menuMaxHeight = 280;
    const spaceBelow = window.innerHeight - rect.bottom;
    const spaceAbove = rect.top;

    let newPosition: 'bottom' | 'top' = 'bottom';
    if (spaceBelow < menuMaxHeight + 20 && spaceAbove > spaceBelow) {
      newPosition = 'top';
    }

    const minMenuWidth = showSearch ? 220 : 140;
    const resolvedWidth = Math.min(Math.max(rect.width, minMenuWidth), window.innerWidth - 16);
    const clampedLeft = Math.max(8, Math.min(rect.left, window.innerWidth - resolvedWidth - 8));

    const style: React.CSSProperties = {
      position: 'fixed',
      left: clampedLeft,
      width: resolvedWidth,
      zIndex: Number(lightTokens.zIndex.floatingMenu),
    };

    if (newPosition === 'top') {
      style.bottom = window.innerHeight - rect.top + 4;
    } else {
      style.top = rect.bottom + 4;
    }

    return { position: newPosition, style };
  }, [showSearch]);

  const updatePosition = useCallback(() => {
    const calculated = calculatePosition();
    if (calculated) {
      setPosition(calculated.position);
      setMenuStyle(calculated.style);
    }
  }, [calculatePosition]);

  const openMenu = useCallback(() => {
    if (disabled) return;
    setSearchQuery('');
    updatePosition();
    if (dropdownRef.current) {
      initialTriggerRectRef.current = dropdownRef.current.getBoundingClientRect();
    }
    setIsOpen(true);
  }, [disabled, updatePosition]);

  const closeMenu = useCallback(() => {
    setIsOpen(false);
    setSearchQuery('');
    initialTriggerRectRef.current = null;
  }, []);

  useEffect(() => {
    if (disabled) {
      const frameId = requestAnimationFrame(() => closeMenu());
      return () => cancelAnimationFrame(frameId);
    }
    return undefined;
  }, [disabled, closeMenu]);

  useEffect(() => {
    if (!isOpen) {
      return undefined;
    }

    const handleClickOutside = (event: MouseEvent) => {
      const targetNode = event.target as Node | null;
      if (
        dropdownRef.current &&
        targetNode instanceof Node &&
        (dropdownRef.current.contains(targetNode) || menuRef.current?.contains(targetNode))
      ) {
        return;
      }
      closeMenu();
    };

    const handleScroll = (event: Event) => {
      const targetNode = event.target as Node | null;
      if (
        menuRef.current &&
        targetNode instanceof Node &&
        (menuRef.current === targetNode || menuRef.current.contains(targetNode))
      ) {
        return;
      }

      if (dropdownRef.current && initialTriggerRectRef.current) {
        const currentRect = dropdownRef.current.getBoundingClientRect();
        const hasMoved =
          Math.abs(currentRect.top - initialTriggerRectRef.current.top) > 1 ||
          Math.abs(currentRect.left - initialTriggerRectRef.current.left) > 1;
        if (!hasMoved) {
          return;
        }
      }

      closeMenu();
    };

    document.addEventListener('mousedown', handleClickOutside);
    window.addEventListener('scroll', handleScroll, true);
    return () => {
      document.removeEventListener('mousedown', handleClickOutside);
      window.removeEventListener('scroll', handleScroll, true);
    };
  }, [isOpen, closeMenu]);

  // Focus management when opening
  useEffect(() => {
    if (isOpen && menuRef.current) {
      if (showSearch) {
        const searchInput = searchInputRef.current;
        if (searchInput) {
          requestAnimationFrame(() => searchInput.focus({ preventScroll: true }));
          return;
        }
      }
      // Try to find selected option first
      const selectedBtn = menuRef.current.querySelector<HTMLButtonElement>(
        '.selected:not(:disabled)'
      );
      if (selectedBtn) {
        requestAnimationFrame(() => selectedBtn.focus({ preventScroll: true }));
      } else {
        const firstButton = menuRef.current.querySelector<HTMLButtonElement>(
          '.dropdown-item:not(:disabled)'
        );
        if (firstButton) {
          requestAnimationFrame(() => firstButton.focus({ preventScroll: true }));
        }
      }
    }
  }, [isOpen, showSearch]);

  useLayoutEffect(() => {
    if (isOpen) {
      updatePosition();
      if (dropdownRef.current && !initialTriggerRectRef.current) {
        initialTriggerRectRef.current = dropdownRef.current.getBoundingClientRect();
      }
    } else {
      initialTriggerRectRef.current = null;
    }
  }, [isOpen, updatePosition]);

  const handleSelect = (option: DropdownOption) => {
    if (option.disabled) {
      return;
    }
    onChange(option.value);
    closeMenu();
    triggerRef.current?.focus({ preventScroll: true });
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (disabled) {
      return;
    }

    if (e.key === 'Escape') {
      e.preventDefault();
      closeMenu();
      triggerRef.current?.focus({ preventScroll: true });
      return;
    }

    if (!isOpen) {
      if (e.key === 'ArrowDown' || e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        openMenu();
      }
      return;
    }

    if (menuRef.current) {
      const searchInput = searchInputRef.current;
      const buttons = Array.from(
        menuRef.current.querySelectorAll<HTMLButtonElement>('.dropdown-item:not(:disabled)')
      );
      const activeElement = document.activeElement;
      const focusOption = (target: HTMLButtonElement | undefined) => {
        if (!target) return;
        target.focus();
        target.scrollIntoView?.({ block: 'nearest' });
      };

      if (searchInput && activeElement === searchInput) {
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          focusOption(buttons[0]);
        } else if (e.key === 'Tab' && !e.shiftKey && filteredOptions.length > 0) {
          e.preventDefault();
          closeMenu();
          triggerRef.current?.focus({ preventScroll: true });
        } else if (e.key === 'Tab' && e.shiftKey) {
          e.preventDefault();
          closeMenu();
          triggerRef.current?.focus({ preventScroll: true });
        }
        return;
      }

      if (
        searchInput &&
        e.key === 'Tab' &&
        e.shiftKey &&
        activeElement instanceof HTMLElement &&
        activeElement.classList.contains('dropdown-empty-clear')
      ) {
        e.preventDefault();
        searchInput.focus();
        return;
      }

      const currentIndex = buttons.indexOf(activeElement as HTMLButtonElement);

      switch (e.key) {
        case 'ArrowDown':
          e.preventDefault();
          if (buttons.length === 0) return;
          if (currentIndex === buttons.length - 1) {
            if (searchInput) {
              searchInput.focus();
            } else {
              focusOption(buttons[0]);
            }
          } else {
            focusOption(buttons[currentIndex + 1]);
          }
          break;

        case 'ArrowUp':
          e.preventDefault();
          if (buttons.length === 0) return;
          if (currentIndex === 0 || currentIndex === -1) {
            if (searchInput) {
              searchInput.focus();
            } else {
              focusOption(buttons[buttons.length - 1]);
            }
          } else {
            focusOption(buttons[currentIndex - 1]);
          }
          break;

        case 'Home':
          e.preventDefault();
          focusOption(buttons[0]);
          break;

        case 'End':
          e.preventDefault();
          focusOption(buttons[buttons.length - 1]);
          break;

        case 'Tab':
          e.preventDefault();
          closeMenu();
          triggerRef.current?.focus({ preventScroll: true });
          break;

        default: {
          // Standard key redirects typing back to search input
          const isAlphanumeric = /^[a-zA-Z0-9]$/.test(e.key);
          if (searchInput && isAlphanumeric && !e.ctrlKey && !e.metaKey && !e.altKey) {
            e.preventDefault();
            searchInput.focus();
            setSearchQuery((prev) => prev + e.key);
          }
          break;
        }
      }
    }
  };

  const normalizedQuery = searchQuery.trim().toLowerCase();
  const filteredOptions =
    showSearch && normalizedQuery
      ? options.filter((opt) => {
          const labelText = typeof opt.label === 'string' ? opt.label : (opt.ariaLabel ?? '');
          return (
            labelText.toLowerCase().includes(normalizedQuery) ||
            opt.value.toLowerCase().includes(normalizedQuery) ||
            (opt.description?.toLowerCase().includes(normalizedQuery) ?? false) ||
            (opt.group?.toLowerCase().includes(normalizedQuery) ?? false)
          );
        })
      : options;

  const hasGroups = filteredOptions.some((option) => Boolean(option.group));

  // Keep scroll-edge fades synced when menu opens, query changes, or container resizes
  // biome-ignore lint/correctness/useExhaustiveDependencies: re-measure scroll edges when query or result count changes
  useLayoutEffect(() => {
    if (!isOpen) {
      return undefined;
    }
    updateScrollEdges();
    const scrollEl = scrollRef.current;
    if (!scrollEl || typeof ResizeObserver !== 'function') {
      return undefined;
    }
    const observer = new ResizeObserver(() => {
      updateScrollEdges();
    });
    observer.observe(scrollEl);
    return () => observer.disconnect();
  }, [isOpen, normalizedQuery, filteredOptions.length, updateScrollEdges]);

  return (
    <div
      className={`dropdown-container ${className}`}
      ref={dropdownRef}
      style={style}
      onKeyDown={handleKeyDown}
    >
      <button
        ref={triggerRef}
        type="button"
        id={id}
        className={`dropdown-trigger ${isOpen ? 'active' : ''} ${disabled ? 'disabled' : ''}`}
        onClick={() => {
          if (disabled) {
            return;
          }
          if (isOpen) {
            closeMenu();
          } else {
            openMenu();
          }
        }}
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={isOpen}
        aria-label={ariaLabel}
      >
        <span className="dropdown-value">
          {selectedOption ? selectedOption.label : placeholder}
        </span>
        <ChevronDownIcon className="dropdown-icon" />
      </button>

      {isMenuRendered && (
        <ModalPortal>
          <div
            ref={menuRef}
            className={`dropdown-menu position-${position} sona-popover-motion`}
            data-origin={position === 'top' ? 'bottom-left' : 'top-left'}
            data-closing={isMenuClosing ? 'true' : undefined}
            aria-hidden={isMenuClosing ? 'true' : undefined}
            inert={isMenuClosing || undefined}
            role="listbox"
            style={{
              position: 'fixed',
              visibility: menuStyle.left !== undefined ? 'visible' : 'hidden',
              ...menuStyle,
            }}
            onKeyDown={(e) => {
              e.stopPropagation();
              handleKeyDown(e);
            }}
          >
            {showSearch && (
              <div className="dropdown-search-wrapper">
                <SearchInput
                  ref={searchInputRef}
                  size="sm"
                  placeholder={t('common.search_placeholder', { defaultValue: 'Search...' })}
                  aria-label={t('common.search', { defaultValue: 'Search' })}
                  value={searchQuery}
                  onValueChange={setSearchQuery}
                  onClick={(e) => e.stopPropagation()}
                  clearLabel={t('common.clear_search', { defaultValue: 'Clear Search' })}
                />
              </div>
            )}
            <div
              ref={scrollRef}
              className="dropdown-options-scroll"
              data-has-groups={hasGroups ? 'true' : undefined}
              data-scroll-top={scrollEdges.top ? 'true' : undefined}
              data-scroll-bottom={scrollEdges.bottom ? 'true' : undefined}
              onScroll={updateScrollEdges}
            >
              {filteredOptions.length === 0 ? (
                <div className="dropdown-empty">
                  <span>{t('common.no_results', { defaultValue: 'No matching options' })}</span>
                  {searchQuery && (
                    <button
                      type="button"
                      className="dropdown-empty-clear"
                      onClick={(e) => {
                        e.stopPropagation();
                        setSearchQuery('');
                        searchInputRef.current?.focus();
                      }}
                    >
                      {t('common.clear_search', { defaultValue: 'Clear Search' })}
                    </button>
                  )}
                </div>
              ) : (
                (() => {
                  let lastGroup: string | undefined = '';
                  return filteredOptions.map((option) => {
                    const isSelected = option.value === value;
                    const header =
                      option.group && option.group !== lastGroup ? (
                        <div key={`group-${option.group}`} className="dropdown-group-header">
                          {option.group}
                        </div>
                      ) : null;
                    lastGroup = option.group;
                    return (
                      <React.Fragment key={option.value}>
                        {header}
                        <Tooltip
                          content={option.description}
                          placement="right"
                          multiline
                          disabled={!option.description}
                        >
                          <button
                            type="button"
                            className={`dropdown-item ${isSelected ? 'selected' : ''}`}
                            onClick={() => handleSelect(option)}
                            role="option"
                            aria-selected={isSelected}
                            aria-label={option.ariaLabel}
                            aria-disabled={option.disabled || undefined}
                            disabled={option.disabled}
                            tabIndex={-1}
                            style={option.style}
                          >
                            <span className="dropdown-item-content">
                              <span>{option.label}</span>
                              {option.description && (
                                <span className="dropdown-item-description">
                                  {option.description}
                                </span>
                              )}
                            </span>
                            {isSelected && (
                              <CheckIcon
                                className="dropdown-item-check"
                                width={14}
                                height={14}
                                aria-hidden="true"
                              />
                            )}
                          </button>
                        </Tooltip>
                      </React.Fragment>
                    );
                  });
                })()
              )}
            </div>
          </div>
        </ModalPortal>
      )}
    </div>
  );
}
