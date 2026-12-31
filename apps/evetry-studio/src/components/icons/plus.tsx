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
      <path d="M12.001 4.00101V20.001" />
      <path d="M20.001 12.001L4.00098 12.001" />
    </svg>
  );
}
