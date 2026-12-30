import { baseIconProps, type IconProps } from "./types";

export function TextIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M5 6V4h14v2M12 4v16M9 20h6" />
    </svg>
  );
}
