import { baseIconProps, type IconProps } from "./types";

export function PlusIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M12 5v14M5 12h14" />
    </svg>
  );
}
