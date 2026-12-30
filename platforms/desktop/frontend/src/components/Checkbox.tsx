interface CheckboxProps {
  checked: boolean;
  indeterminate?: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
  label?: string;
  className?: string;
  'aria-label'?: string;
}

export function Checkbox({
  checked,
  indeterminate = false,
  disabled = false,
  onChange,
  label,
  className = '',
  'aria-label': ariaLabel,
}: CheckboxProps) {
  const handleToggle = (e: React.MouseEvent | React.KeyboardEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (disabled) return;
    onChange(indeterminate || !checked);
  };

  return (
    <div
      className={`sona-checkbox-container checkbox-container ${className}`.trim()}
      role="checkbox"
      aria-checked={indeterminate ? 'mixed' : checked}
      aria-disabled={disabled || undefined}
      aria-label={ariaLabel || label}
      tabIndex={disabled ? -1 : 0}
      onClick={handleToggle}
      onKeyDown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          handleToggle(e);
        }
      }}
    >
      <span
        className={`sona-checkbox-box checkbox-icon${indeterminate ? ' is-indeterminate' : checked ? ' is-checked' : ''}`}
        aria-hidden="true"
      />
      {label && <span className="sona-checkbox-label">{label}</span>}
    </div>
  );
}
