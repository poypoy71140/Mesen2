using Avalonia;
using Avalonia.Media;

namespace Mesen.Controls
{
	/// <summary>12x12 pixel art icons used by the Mini NES home screen</summary>
	public static class MiniNesIcons
	{
		public const int Size = 12;

		public static readonly Geometry Display = Parse(
			"..#......#..",
			"...#....#...",
			"....#..#....",
			"############",
			"#..........#",
			"#.######.#.#",
			"#.######...#",
			"#.######.#.#",
			"#.######...#",
			"#..........#",
			"############",
			"..##....##.."
		);

		public static readonly Geometry Gamepad = Parse(
			"............",
			"............",
			"############",
			"#..........#",
			"#..#.......#",
			"#.###..#.#.#",
			"#..#.......#",
			"#..........#",
			"############",
			"............",
			"............",
			"............"
		);

		public static readonly Geometry Options = Parse(
			".....##.....",
			".##.####.##.",
			".##########.",
			"..########..",
			".####..####.",
			"####....####",
			"####....####",
			".####..####.",
			"..########..",
			".##########.",
			".##.####.##.",
			".....##....."
		);

		public static readonly Geometry Folder = Parse(
			"............",
			".####.......",
			"######......",
			"############",
			"#..........#",
			"#..........#",
			"#..........#",
			"#..........#",
			"#..........#",
			"#..........#",
			"############",
			"............"
		);

		public static readonly Geometry Cartridge = Parse(
			"############",
			"#.#.#.#.#.##",
			"#.#.#.#.#.##",
			"############",
			"##........##",
			"##........##",
			"##........##",
			"##........##",
			"############",
			"############",
			".##########.",
			".##########."
		);

		public static readonly Geometry Language = Parse(
			"...######...",
			"..#..##..#..",
			".#..#..#..#.",
			"#...#..#...#",
			"############",
			"#..#....#..#",
			"#..#....#..#",
			"############",
			"#...#..#...#",
			".#..#..#..#.",
			"..#..##..#..",
			"...######..."
		);

		public static readonly Geometry Stopwatch = Parse(
			"....####....",
			".....##.....",
			"...######.#.",
			"..#......#..",
			".#...##...#.",
			".#...##...#.",
			".#...##...#.",
			".#...####.#.",
			".#...####.#.",
			".#........#.",
			"..#......#..",
			"...######..."
		);

		public static readonly Geometry Menu = Parse(
			"............",
			".##########.",
			".##########.",
			"............",
			"............",
			".##########.",
			".##########.",
			"............",
			"............",
			".##########.",
			".##########.",
			"............"
		);

		private static Geometry Parse(params string[] rows)
		{
			StreamGeometry geometry = new();
			using StreamGeometryContext context = geometry.Open();
			for(int y = 0; y < rows.Length; y++) {
				for(int x = 0; x < rows[y].Length; x++) {
					if(rows[y][x] != '#') {
						continue;
					}

					//Merge consecutive pixels to avoid visible seams between them
					int start = x;
					while(x + 1 < rows[y].Length && rows[y][x + 1] == '#') {
						x++;
					}
					context.BeginFigure(new Point(start, y), true);
					context.LineTo(new Point(x + 1, y));
					context.LineTo(new Point(x + 1, y + 1.02));
					context.LineTo(new Point(start, y + 1.02));
					context.EndFigure(true);
				}
			}
			return geometry;
		}
	}
}
