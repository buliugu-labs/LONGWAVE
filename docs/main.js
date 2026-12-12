// LONGWAVE 官网交互：导航状态、移动端菜单、入场动画、代码复制
(function () {
  "use strict";

  // 主题切换：暗=纯黑 / 亮=纯白；选择持久化；logo 与 favicon 随主题换版
  var root = document.documentElement;
  var themeToggle = document.getElementById("theme-toggle");
  function applyTheme(t) {
    root.setAttribute("data-theme", t);
    var logo = t === "light" ? "logo-light.svg" : "logo.svg";
    var mark = document.querySelector(".brand-mark");
    if (mark) mark.setAttribute("src", logo);
    var fav = document.querySelector("link[rel='icon']");
    if (fav) fav.setAttribute("href", logo);
  }
  if (themeToggle) {
    themeToggle.addEventListener("click", function () {
      var next = root.getAttribute("data-theme") === "light" ? "dark" : "light";
      try {
        localStorage.setItem("lw-site-theme", next);
      } catch (e) {}
      applyTheme(next);
    });
  }
  applyTheme(root.getAttribute("data-theme") || "dark");

  // 导航滚动加底线
  var nav = document.querySelector(".nav");
  var onScroll = function () {
    nav.classList.toggle("scrolled", window.scrollY > 8);
  };
  window.addEventListener("scroll", onScroll, { passive: true });
  onScroll();

  // 移动端菜单
  var toggle = document.querySelector(".nav-toggle");
  var links = document.getElementById("nav-links");
  toggle.addEventListener("click", function () {
    var open = links.classList.toggle("open");
    toggle.setAttribute("aria-expanded", open ? "true" : "false");
    toggle.setAttribute("aria-label", open ? "关闭菜单" : "打开菜单");
  });
  links.addEventListener("click", function (e) {
    if (e.target.tagName === "A") {
      links.classList.remove("open");
      toggle.setAttribute("aria-expanded", "false");
    }
  });

  // 入场动画
  var revealEls = document.querySelectorAll(".reveal");
  if ("IntersectionObserver" in window) {
    var io = new IntersectionObserver(
      function (entries) {
        entries.forEach(function (entry) {
          if (entry.isIntersecting) {
            entry.target.classList.add("in");
            io.unobserve(entry.target);
          }
        });
      },
      { threshold: 0.12 }
    );
    revealEls.forEach(function (el) {
      io.observe(el);
    });
  } else {
    revealEls.forEach(function (el) {
      el.classList.add("in");
    });
  }

  // 设备条自动横向滚动：内容无缝循环，按住暂停、松开续走
  (function () {
    var strip = document.querySelector(".devices");
    if (!strip) return;
    var originals = Array.prototype.slice.call(strip.querySelectorAll(".device"));
    if (originals.length < 2) return;
    originals.forEach(function (d) {
      var c = d.cloneNode(true);
      c.setAttribute("aria-hidden", "true");
      strip.appendChild(c);
    });
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;

    var paused = false;
    var last = null;
    var wrapAt = 0;
    var pos = strip.scrollLeft; // 自持浮点位置：scrollLeft 会被量化成整像素，
                               // 高刷屏上每帧步长不足 1px 时直接赋量会被抹成零
    var lastWrite = pos;
    function measure() {
      var firstClone = strip.querySelectorAll(".device")[originals.length];
      if (firstClone) wrapAt = firstClone.offsetLeft - originals[0].offsetLeft;
    }
    function frame(t) {
      if (last != null && !paused) {
        var cur = strip.scrollLeft;
        if (Math.abs(cur - lastWrite) >= 1) pos = cur; // 手动滚过（滚轮/拖动）→ 同步
        var dt = Math.min(t - last, 64); // 钳制帧间隔，防止后台回来时一跳
        if (!wrapAt) measure();
        pos += dt * 0.045; // ~45px/s
        if (wrapAt && pos >= wrapAt) pos -= wrapAt;
        strip.scrollLeft = pos;
        lastWrite = pos;
      }
      last = t;
      requestAnimationFrame(frame);
    }
    requestAnimationFrame(frame);
    // 布局变化（字体/图片加载完、窗口缩放）后重测回卷点
    window.addEventListener("load", function () { wrapAt = 0; });
    window.addEventListener("resize", function () { wrapAt = 0; });

    strip.addEventListener("pointerdown", function () { paused = true; });
    window.addEventListener("pointerup", function () { paused = false; });
    window.addEventListener("pointercancel", function () { paused = false; });
  })();

  // 终端卡片复制按钮
  var copyBtn = document.querySelector(".copy-btn");
  if (copyBtn) {
    copyBtn.addEventListener("click", function () {
      var target = document.getElementById(copyBtn.getAttribute("data-copy"));
      if (!target) return;
      var text = target.innerText;
      var done = function () {
        copyBtn.style.color = "#e9e7e1";
        setTimeout(function () {
          copyBtn.style.color = "";
        }, 1200);
      };
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(text).then(done, function () {});
      } else {
        var ta = document.createElement("textarea");
        ta.value = text;
        document.body.appendChild(ta);
        ta.select();
        try {
          document.execCommand("copy");
          done();
        } catch (e) {}
        document.body.removeChild(ta);
      }
    });
  }
})();