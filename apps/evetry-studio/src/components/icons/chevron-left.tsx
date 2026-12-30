import { baseIconProps, type IconProps } from "./types";

export function ChevronLeftIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M15 6l-6 6 6 6" />
    </svg>
  );
}
