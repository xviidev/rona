import { baseIconProps, type IconProps } from "./types";

export function ChevronRightIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M9 6l6 6-6 6" />
    </svg>
  );
}
