import { baseIconProps, type IconProps } from "./types";

export function ShapesIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M12 3l4.5 7.5h-9L12 3Z" /><circle cx="7" cy="17" r="3.5" /><rect x="14" y="13.5" width="6.5" height="6.5" rx="1" />
    </svg>
  );
}
