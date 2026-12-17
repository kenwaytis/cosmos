# Offline Windows fixture factory. Run only inside the CLI acceptance sandbox.
param([string]$Sdk, [string]$Directory, [string]$Nonce)
$ErrorActionPreference='Stop'
Add-Type -Path $Sdk
Add-Type -ReferencedAssemblies $Sdk,"$PSHOME/System.IO.Packaging.dll",'mscorlib','WindowsBase','System','System.Xml','System.Runtime','System.Collections','System.Linq','System.Xml.ReaderWriter','System.IO' -TypeDefinition @"
using System;
using System.Linq;
using DocumentFormat.OpenXml;
using DocumentFormat.OpenXml.Packaging;
using DocumentFormat.OpenXml.Validation;
using W=DocumentFormat.OpenXml.Wordprocessing;
using X=DocumentFormat.OpenXml.Spreadsheet;
using P=DocumentFormat.OpenXml.Presentation;
using A=DocumentFormat.OpenXml.Drawing;
public static class Documents {
    static void Check(OpenXmlPackage pkg) {
        var err=new OpenXmlValidator().Validate(pkg).FirstOrDefault();
        if(err!=null) throw new Exception(err.Description+" "+err.Path.XPath);
    }
    static W.Paragraph Para(string text) {
        return new W.Paragraph(new W.Run(new W.Text(text)));
    }
    static W.TableRow Row(string a,string b) {
        return new W.TableRow(new W.TableCell(Para(a)),new W.TableCell(Para(b)));
    }
    public static void Word(string path,string tag) {
        using(var doc=WordprocessingDocument.Create(path,WordprocessingDocumentType.Document)) {
            var part=doc.AddMainDocumentPart();
            part.Document=new W.Document(new W.Body(Para("第一季度 检查报告"),
                new W.Table(new W.TableProperties(),new W.TableGrid(new W.GridColumn(),new W.GridColumn()),
                    Row("地区","结论"),Row("杭州","验收通过 "+tag)),Para("内部附录 私密"+tag)));
            Check(doc);
        }
    }
    static X.Cell Cell(string addr,int index) {
        return new X.Cell(new X.CellValue(index.ToString())){CellReference=addr,DataType=X.CellValues.SharedString};
    }
    public static void Excel(string path,string tag) {
        using(var doc=SpreadsheetDocument.Create(path,SpreadsheetDocumentType.Workbook)) {
            var part=doc.AddWorkbookPart(); var sheets=new X.Sheets();
            part.Workbook=new X.Workbook(sheets);
            var strings=part.AddNewPart<SharedStringTablePart>();
            strings.SharedStringTable=new X.SharedStringTable();
            foreach(var text in new[]{"项目","结论","温度","验收通过 "+tag,"私密"+tag,"验收通过 旁表"+tag})
                strings.SharedStringTable.AppendChild(new X.SharedStringItem(new X.Text(text)));
            for(uint i=1;i<=2;i++) {
                var page=part.AddNewPart<WorksheetPart>();
                page.Worksheet=new X.Worksheet(new X.SheetData(
                    new X.Row(Cell("A1",0),Cell("B1",1)){RowIndex=1U},
                    new X.Row(Cell("A2",2),Cell("B2",i==1?5:3),Cell("C2",4)){RowIndex=2U}));
                sheets.AppendChild(new X.Sheet(){Id=part.GetIdOfPart(page),SheetId=i,Name=i==1?"旧数据":"杭州 一季度"});
            }
            Check(doc);
        }
    }
    static P.ShapeTree Tree() {
        return new P.ShapeTree(new P.NonVisualGroupShapeProperties(new P.NonVisualDrawingProperties(){Id=1U,Name=""},
            new P.NonVisualGroupShapeDrawingProperties(),new P.ApplicationNonVisualDrawingProperties()),new P.GroupShapeProperties());
    }
    public static void Slides(string path,string tag) {
        using(var doc=PresentationDocument.Create(path,PresentationDocumentType.Presentation)) {
            var part=doc.AddPresentationPart();var ids=new P.SlideIdList();
            var master=part.AddNewPart<SlideMasterPart>();var layout=master.AddNewPart<SlideLayoutPart>();
            layout.SlideLayout=new P.SlideLayout(new P.CommonSlideData(Tree())){Type=P.SlideLayoutValues.Blank};
            layout.AddPart(master);
            master.SlideMaster=new P.SlideMaster(new P.CommonSlideData(Tree()),new P.ColorMap(){Background1=A.ColorSchemeIndexValues.Light1,Text1=A.ColorSchemeIndexValues.Dark1,Background2=A.ColorSchemeIndexValues.Light2,Text2=A.ColorSchemeIndexValues.Dark2,Accent1=A.ColorSchemeIndexValues.Accent1,Accent2=A.ColorSchemeIndexValues.Accent2,Accent3=A.ColorSchemeIndexValues.Accent3,Accent4=A.ColorSchemeIndexValues.Accent4,Accent5=A.ColorSchemeIndexValues.Accent5,Accent6=A.ColorSchemeIndexValues.Accent6,Hyperlink=A.ColorSchemeIndexValues.Hyperlink,FollowedHyperlink=A.ColorSchemeIndexValues.FollowedHyperlink},new P.SlideLayoutIdList(new P.SlideLayoutId(){Id=2147483649U,RelationshipId=master.GetIdOfPart(layout)}));
            part.Presentation=new P.Presentation(new P.SlideMasterIdList(new P.SlideMasterId(){Id=2147483648U,RelationshipId=part.GetIdOfPart(master)}),ids,new P.SlideSize(){Cx=9144000,Cy=6858000},new P.NotesSize(){Cx=6858000L,Cy=9144000L});
            foreach(var text in new[]{"验收通过 私密"+tag,"杭州团队 验收通过 "+tag}) {
                var slide=part.AddNewPart<SlidePart>();slide.AddPart(layout);var tree=Tree();
                tree.AppendChild(new P.Shape(new P.NonVisualShapeProperties(new P.NonVisualDrawingProperties(){Id=2U,Name="标题"},new P.NonVisualShapeDrawingProperties(){TextBox=true},new P.ApplicationNonVisualDrawingProperties()),
                    new P.ShapeProperties(new A.Transform2D(new A.Offset(){X=100000L,Y=100000L},new A.Extents(){Cx=8000000L,Cy=2000000L}),new A.PresetGeometry(new A.AdjustValueList()){Preset=A.ShapeTypeValues.Rectangle}),
                    new P.TextBody(new A.BodyProperties(),new A.ListStyle(),new A.Paragraph(new A.Run(new A.Text(text))))));
                slide.Slide=new P.Slide(new P.CommonSlideData(tree));
                ids.AppendChild(new P.SlideId(){Id=256U+(uint)ids.ChildElements.Count,RelationshipId=part.GetIdOfPart(slide)});
            }
            Check(doc);
        }
    }
}
"@
[Documents]::Word((Join-Path $Directory '中文 表格.docx'),$Nonce)
[Documents]::Excel((Join-Path $Directory '中文 报表.xlsx'),$Nonce)
[Documents]::Slides((Join-Path $Directory '中文 汇报.pptx'),$Nonce)

