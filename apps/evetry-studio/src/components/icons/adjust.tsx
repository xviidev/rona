import { baseIconProps, type IconProps } from "./types";

export function AdjustIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M4 6h4M12 6h8M4 12h10M18 12h2M4 18h6M14 18h6" /><circle cx="10" cy="6" r="2" /><circle cx="16" cy="12" r="2" /><circle cx="12" cy="18" r="2" />
    </svg>
  );
}
