import { baseIconProps, type IconProps } from "./types";

export function ChevronDownIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M6 9l6 6 6-6" />
    </svg>
  );
}
