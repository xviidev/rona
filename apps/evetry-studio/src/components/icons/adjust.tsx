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
      <path d="M2.99982 12.0002H10.9998" />
      <path d="M13.9998 5.00015L20.9998 5.00015" />
      <path d="M11.9998 19.0002L20.9998 19.0002" />
      <path d="M2.99982 5.00015H9.99982M9.99982 5.00015V3.00015M9.99982 5.00015V7.00015" />
      <path d="M2.99982 19.0002H7.99982M7.99982 19.0002V17.0002M7.99982 19.0002V21.0002" />
      <path d="M14.9998 12.0002L20.9998 12.0002M14.9998 12.0002V10.0002M14.9998 12.0002V14.0002" />
    </svg>
  );
}
